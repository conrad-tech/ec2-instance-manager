//! Scripts -> Fix Duplicate UUID: the bundled script, the command that runs
//! it, and the reading of what it printed. Pure: no AWS, no egui.

/// The bundled `ec2.fix-duplicate-uuid.sh`. Dry run unless given `--apply`.
pub const SCRIPT: &str = include_str!("../assets/scripts/ec2_fix_duplicate_uuid.sh");

/// Printed after the script with its exit status. The wrapper itself exits 0:
/// the script exits 1 after printing its totals whenever a disk failed or was
/// skipped, and SSM would then report `Failed` and drop the output, losing the
/// very counts that say what was rewritten.
const RC_MARKER: &str = "__FIXUUID_RC__";

/// What one host's run came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostOutcome {
    /// No duplicate XFS UUID or ESP ID on any secondary disk.
    Clean,
    /// The script's own totals: duplicates found, IDs changed, failed/skipped.
    Found { found: u32, changed: u32, failed: u32 },
    /// The script did not report: bad start, cut-off output.
    Failed(String),
}

/// The one shell line to send over SSM. The script is decoded to a temp file
/// and run with stdin on /dev/null: piping it into `bash` would let anything
/// that reads stdin (`dnf`, `xfs_admin`) swallow the rest of the script.
/// `--apply` is passed as the script's first argument only when asked for.
pub fn command(apply: bool) -> String {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(SCRIPT.as_bytes());
    let arg = if apply { " --apply" } else { "" };
    format!(
        "f=$(mktemp) && echo {b64} | base64 -d > \"$f\" && bash \"$f\"{arg} </dev/null; rc=$?; rm -f \"$f\"; echo \"{RC_MARKER}$rc\"; exit 0"
    )
}

/// Read one host's output. Anything that does not carry the script's totals
/// line is a failure, never a clean host: cut-off output must not read as OK.
pub fn parse_output(out: &str, _apply: bool) -> HostOutcome {
    const STARTS: [&str; 4] = [
        "Run as root",
        "Missing required command",
        "Unknown argument",
        "Could not determine",
    ];
    // The exit status marker is the proof the wrapper ran to its end: without
    // it the output may be cut off, so nothing in it is trusted.
    let rc: Option<i32> = out
        .lines()
        .rev()
        .find_map(|l| l.trim().strip_prefix(RC_MARKER))
        .and_then(|n| n.trim().parse().ok());
    let Some(rc) = rc else {
        return HostOutcome::Failed("no result from the script".to_string());
    };
    if let Some(line) = out.lines().map(str::trim).find(|l| STARTS.iter().any(|s| l.starts_with(s))) {
        return HostOutcome::Failed(line.to_string());
    }
    for line in out.lines() {
        let Some(rest) = line.trim().strip_prefix("Duplicates found:") else { continue };
        let nums: Vec<u32> = rest
            .split_whitespace()
            .filter_map(|w| w.parse().ok())
            .collect();
        if let [found, changed, failed] = nums[..] {
            return if found == 0 && failed == 0 {
                HostOutcome::Clean
            } else {
                HostOutcome::Found { found, changed, failed }
            };
        }
    }
    HostOutcome::Failed(format!("the script ended (exit {rc}) without its totals"))
}

impl HostOutcome {
    /// Nothing left to do on this host for the run that produced it.
    pub fn is_ok(&self, apply: bool) -> bool {
        match self {
            HostOutcome::Clean => true,
            HostOutcome::Found { found, changed, failed } => {
                apply && *failed == 0 && changed == found
            }
            HostOutcome::Failed(_) => false,
        }
    }

    pub fn summary(&self) -> String {
        match self {
            HostOutcome::Clean => "ok: no duplicate IDs".to_string(),
            HostOutcome::Found { found, changed, failed } if *failed > 0 => {
                format!("needs attention: {found} found, {changed} changed, {failed} failed or skipped")
            }
            HostOutcome::Found { found, changed, .. } if changed == found => {
                format!("fixed: {changed} of {found} IDs regenerated")
            }
            HostOutcome::Found { found, .. } => format!("duplicates found: {found}"),
            HostOutcome::Failed(m) => format!("failed: {m}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_script_has_no_curly_quotes() {
        for c in ['\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}'] {
            assert!(!SCRIPT.contains(c), "curly quote {c:?} in the script");
        }
    }

    #[test]
    fn the_script_changes_nothing_without_apply() {
        // Executable lines only: the header comment names these commands too.
        let code: String = SCRIPT
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .map(|l| format!("{l}\n"))
            .collect();
        let guard = code.find("if [[ $APPLY -ne 1 ]]").expect("dry-run guard");
        assert!(code[guard..].contains("continue"));
        for verb in ["xfs_admin -U generate", "mlabel -N", "dnf install", "mount -o nouuid"] {
            let at = code.find(verb).unwrap_or_else(|| panic!("{verb} missing"));
            assert!(at > guard, "{verb} sits before the dry-run guard");
        }
    }

    #[test]
    fn command_adds_apply_only_when_asked() {
        assert!(!command(false).contains("--apply"));
        assert!(command(true).contains("\"$f\" --apply </dev/null"));
        assert!(command(false).contains("\"$f\" </dev/null"));
        assert!(command(false).starts_with("f=$(mktemp)"));
    }

    #[test]
    fn a_dry_run_with_duplicates_is_found_not_ok() {
        let o = parse_output("x\nDuplicates found: 2 changed: 0 failed/skipped: 0\n__FIXUUID_RC__0\n", false);
        assert_eq!(o, HostOutcome::Found { found: 2, changed: 0, failed: 0 });
        assert!(!o.is_ok(false));
    }

    #[test]
    fn an_apply_that_changed_everything_is_ok() {
        assert!(HostOutcome::Found { found: 2, changed: 2, failed: 0 }.is_ok(true));
        assert!(!HostOutcome::Found { found: 2, changed: 2, failed: 1 }.is_ok(true));
        assert!(!HostOutcome::Found { found: 2, changed: 1, failed: 0 }.is_ok(true));
    }

    #[test]
    fn no_summary_line_is_failed() {
        assert!(matches!(parse_output("NAME FSTYPE\nnvme0n1", false), HostOutcome::Failed(_)));
        assert!(matches!(parse_output("", true), HostOutcome::Failed(_)));
        assert!(!parse_output("", false).is_ok(false));
    }

    #[test]
    fn the_wrapper_never_exits_nonzero_so_ssm_keeps_the_output() {
        let c = command(true);
        assert!(c.contains("__FIXUUID_RC__$rc") && c.ends_with("exit 0"));
    }

    #[test]
    fn a_script_that_exits_1_after_its_totals_still_reports_them() {
        let out = "DUPLICATE: /dev/x (xfs)\n  SKIP: mounted\nDuplicates found: 1 changed: 0 failed/skipped: 1\n__FIXUUID_RC__1\n";
        let o = parse_output(out, false);
        assert_eq!(o, HostOutcome::Found { found: 1, changed: 0, failed: 1 });
        assert!(o.summary().starts_with("needs attention"));
    }

    #[test]
    fn a_missing_rc_marker_is_failed_even_with_totals() {
        let out = "Duplicates found: 0 changed: 0 failed/skipped: 0\n";
        assert!(matches!(parse_output(out, false), HostOutcome::Failed(_)));
    }

    #[test]
    fn a_nonzero_exit_with_no_totals_is_failed() {
        let out = "partial output\n__FIXUUID_RC__1\n";
        assert!(matches!(parse_output(out, true), HostOutcome::Failed(_)));
    }

    #[test]
    fn a_failed_mtools_install_is_counted_not_fatal() {
        let code: String = SCRIPT.lines().filter(|l| !l.trim_start().starts_with('#')).collect::<Vec<_>>().join("\n");
        let at = code.find("dnf install -y mtools").unwrap();
        assert!(code[at..at + 200].contains("|| {"), "dnf failure must be handled, not abort under set -e");
    }

    #[test]
    fn no_duplicates_line_is_clean() {
        let out = "Duplicates found: 0 changed: 0 failed/skipped: 0\nOK: no duplicate XFS UUID or ESP ID on secondary disks.\n__FIXUUID_RC__0\n";
        assert_eq!(parse_output(out, false), HostOutcome::Clean);
        assert!(HostOutcome::Clean.is_ok(false));
    }

    #[test]
    fn a_failing_script_start_is_failed_with_its_line() {
        for line in ["Run as root (sudo).", "Missing required command: xfs_admin", "Could not determine the root disk from /dev/x"] {
            match parse_output(&format!("{line}\n__FIXUUID_RC__1\n"), false) {
                HostOutcome::Failed(m) => assert!(m.contains(line)),
                other => panic!("{other:?}"),
            }
        }
    }
}
