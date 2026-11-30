//! Scripts -> On-Call -> Agent Remediation: the pure half.
//!
//! Reinstalls the CrowdStrike Falcon and/or Qualys Cloud Agent on an EC2
//! instance over SSM. The host-side work is `ec2_agent_remediation/scripts/
//! standalone_remediate_agents.sh`, compiled in unchanged so the Python tool
//! and this app run the very same script. Everything here is text in, text
//! out: building the one command that is sent, and reading what comes back.
//! The GUI makes every AWS call.
//!
//! The wrapper differs from the Python tool's in one deliberate way. The
//! script's own output goes to the **host log only**, and the result markers,
//! the summary JSON and a bounded tail of that log are printed **last**.
//! `get-command-invocation` truncates StandardOutputContent at 24 KB, and the
//! markers the verdict depends on used to sit at the end of an unbounded
//! `tee`: a chatty install pushed them off the cap and a good run read as
//! unconfirmed. A missing marker is still read as failure, never success.

use serde::Deserialize;

/// The host-side script, shared with the Python tool.
pub const REMEDIATE_SCRIPT: &str =
    include_str!("../ec2_agent_remediation/scripts/standalone_remediate_agents.sh");

/// Default directory on the target host for the run's log and summary JSON.
pub const DEFAULT_HOST_LOG_DIR: &str = "/home/ec2-user/logs";

pub const MARKER_RC: &str = "__REMOTE_REMEDIATION_RC__";
pub const MARKER_HOST_LOG: &str = "__REMOTE_HOST_LOG__";
pub const MARKER_SUMMARY_PATH: &str = "__REMOTE_SUMMARY_JSON__";
pub const MARKER_SUMMARY_BEGIN: &str = "__REMOTE_SUMMARY_JSON_BEGIN__";
pub const MARKER_SUMMARY_END: &str = "__REMOTE_SUMMARY_JSON_END__";
pub const MARKER_LOG_BEGIN: &str = "__REMOTE_LOG_BEGIN__";
pub const MARKER_LOG_END: &str = "__REMOTE_LOG_END__";

/// How much of the host log is echoed back, in bytes. Well under the 24 KB
/// SSM cap, which the markers and summary also have to fit inside.
pub const LOG_TAIL_BYTES: u32 = 15000;

/// Which agents to reinstall: one tick per agent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AgentSet {
    pub crowdstrike: bool,
    pub qualys: bool,
}

impl AgentSet {
    pub fn includes_crowdstrike(self) -> bool {
        self.crowdstrike
    }

    pub fn includes_qualys(self) -> bool {
        self.qualys
    }

    pub fn is_empty(self) -> bool {
        !self.crowdstrike && !self.qualys
    }

    /// The script's own flag; `None` when nothing is ticked.
    pub fn flag(self) -> Option<&'static str> {
        match (self.crowdstrike, self.qualys) {
            (true, true) => Some("--both"),
            (false, true) => Some("--qualys-only"),
            (true, false) => Some("--crowdstrike-only"),
            (false, false) => None,
        }
    }

    pub fn label(self) -> &'static str {
        match (self.crowdstrike, self.qualys) {
            (true, true) => "CrowdStrike and Qualys",
            (false, true) => "Qualys",
            (true, false) => "CrowdStrike",
            (false, false) => "no agent",
        }
    }
}

/// StateRAMP accounts are told apart by naming convention: the AWS profile
/// name starts with `sr`. The same rule the Python tool documents, and it is
/// what selects the StateRAMP CrowdStrike CID on the host.
pub fn is_stateramp_profile(profile_name: &str) -> bool {
    profile_name.trim().to_ascii_lowercase().starts_with("sr")
}

/// A directory that is safe to put inside double quotes in the wrapper: an
/// absolute path of letters, digits and `/ . _ -`. Anything else falls back
/// to the default rather than being escaped.
fn safe_host_dir(dir: &str) -> String {
    let d = dir.trim().trim_end_matches('/');
    let ok = d.starts_with('/')
        && d.len() > 1
        && !d.contains("..")
        && d.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-'));
    if ok {
        d.to_string()
    } else {
        DEFAULT_HOST_LOG_DIR.to_string()
    }
}

/// The whole script the host runs, before the app wraps it for SSM.
///
/// `dry_run` passes `--dry-run` to the host script: it still checks the OS,
/// the architecture and the tools it needs, and prints what it would do, but
/// changes nothing. That answers "would this work here" far better than only
/// asking SSM whether the box is online.
pub fn build_remote_command(
    mode: AgentSet,
    stateramp: bool,
    dry_run: bool,
    host_log_dir: &str,
) -> Result<String, String> {
    let mode_flag = mode.flag().ok_or_else(|| "no agent selected".to_string())?;
    let dir = safe_host_dir(host_log_dir);
    let script = REMEDIATE_SCRIPT.replace('\r', "");
    // The two agents are independent alerts, so one failing must not stop the
    // other from being tried.
    let mut flags = format!("{mode_flag} --continue-on-failure");
    if stateramp {
        flags.push_str(" --stateramp");
    }
    if dry_run {
        flags.push_str(" --dry-run");
    }
    Ok(format!(
        r#"#!/bin/bash
set -uo pipefail

RUN_TS=$(date -u +%Y%m%d_%H%M%S)
LOG_DIR="{dir}"
if ! mkdir -p "$LOG_DIR" 2>/dev/null; then LOG_DIR=/var/tmp; fi
HOST_LOG="$LOG_DIR/standalone_remote_remediate_${{RUN_TS}}.log"
SUMMARY_JSON="$LOG_DIR/standalone_remote_remediate_${{RUN_TS}}.json"
# /var/tmp rather than /tmp, which may be mounted noexec.
REMOTE_SCRIPT="/var/tmp/standalone_remediate_agents.sh"
chown ec2-user:ec2-user "$LOG_DIR" 2>/dev/null || true

logger -t ec2-agent-remediation "remote remediation starting mode={mode_flag}" 2>/dev/null || true
echo "[INFO] Remote remediation starting at $(date -u +%Y-%m-%dT%H:%M:%SZ)" >> "$HOST_LOG"

cat > "$REMOTE_SCRIPT" <<'REMOTE_EOF'
{script}
REMOTE_EOF

chmod 700 "$REMOTE_SCRIPT"
bash "$REMOTE_SCRIPT" {flags} --non-interactive --summary-json "$SUMMARY_JSON" >> "$HOST_LOG" 2>&1
RC=$?
rm -f "$REMOTE_SCRIPT"

logger -t ec2-agent-remediation "remote remediation finished rc=${{RC}} mode={mode_flag}" 2>/dev/null || true

echo "{MARKER_RC}=${{RC}}"
echo "{MARKER_HOST_LOG}=${{HOST_LOG}}"
echo "{MARKER_SUMMARY_PATH}=${{SUMMARY_JSON}}"
if [[ -f "$SUMMARY_JSON" ]]; then
  echo "{MARKER_SUMMARY_BEGIN}"
  cat "$SUMMARY_JSON"
  echo "{MARKER_SUMMARY_END}"
fi
echo "{MARKER_LOG_BEGIN}"
tail -c {LOG_TAIL_BYTES} "$HOST_LOG"
echo "{MARKER_LOG_END}"
exit $RC
"#,
        mode_flag = mode_flag,
    ))
}

/// What one host's run said, read out of its SSM output.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostReport {
    /// The script's exit code; `None` when the marker never arrived.
    pub rc: Option<i32>,
    pub host_log: String,
    pub summary_path: String,
    pub summary: Option<Summary>,
    /// The tail of the host log, in order.
    pub log_lines: Vec<String>,
}

/// The script's `--summary-json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Summary {
    pub timestamp_utc: String,
    pub mode: String,
    pub dry_run: bool,
    pub stateramp: bool,
    pub crowdstrike_result: String,
    pub qualys_result: String,
    pub exit_code: i64,
}

fn marker_value(stdout: &str, key: &str) -> String {
    let prefix = format!("{key}=");
    stdout
        .lines()
        .find_map(|l| l.trim_end().strip_prefix(prefix.as_str()))
        .unwrap_or("")
        .trim()
        .to_string()
}

fn between<'a>(stdout: &'a str, begin: &str, end: &str) -> Option<Vec<&'a str>> {
    let mut lines = stdout.lines().map(|l| l.trim_end_matches('\r'));
    lines.by_ref().find(|l| l.trim() == begin)?;
    let mut out = Vec::new();
    for l in lines {
        if l.trim() == end {
            return Some(out);
        }
        out.push(l);
    }
    // No end marker: the output was cut. What arrived is still worth showing.
    Some(out)
}

/// Read a host's SSM output. Never fails: a missing marker is `None` /
/// empty, which [`verdict`] reads as not confirmed.
pub fn parse_output(stdout: &str) -> HostReport {
    let rc = marker_value(stdout, MARKER_RC).parse::<i32>().ok();
    let summary = between(stdout, MARKER_SUMMARY_BEGIN, MARKER_SUMMARY_END)
        .and_then(|l| serde_json::from_str::<Summary>(&l.join("\n")).ok());
    let log_lines = between(stdout, MARKER_LOG_BEGIN, MARKER_LOG_END)
        .map(|l| l.into_iter().map(str::to_string).collect())
        .unwrap_or_default();
    HostReport {
        rc,
        host_log: marker_value(stdout, MARKER_HOST_LOG),
        summary_path: marker_value(stdout, MARKER_SUMMARY_PATH),
        summary,
        log_lines,
    }
}

/// Severity of one host-log line, from the script's `[LEVEL]` tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineLevel {
    Error,
    Warn,
    Info,
}

pub fn classify_line(line: &str) -> LineLevel {
    if line.contains("[ERROR]") {
        LineLevel::Error
    } else if line.contains("[WARN]") {
        LineLevel::Warn
    } else {
        LineLevel::Info
    }
}

/// How a host's run ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Succeeded,
    /// The script ran and reported a failure.
    Failed(String),
    /// Nothing says the script finished: a missing marker, a cut payload.
    /// Treated as a failure by every caller.
    Unconfirmed(String),
}

impl Verdict {
    pub fn is_success(&self) -> bool {
        matches!(self, Verdict::Succeeded)
    }
}

/// The result per agent this run was asked to touch, as `(name, result)`.
pub fn agent_results(report: &HostReport, mode: AgentSet) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let s = report.summary.as_ref();
    if mode.includes_crowdstrike() {
        out.push((
            "CrowdStrike",
            s.map(|s| s.crowdstrike_result.clone())
                .filter(|r| !r.is_empty())
                .unwrap_or_else(|| "UNKNOWN".to_string()),
        ));
    }
    if mode.includes_qualys() {
        out.push((
            "Qualys",
            s.map(|s| s.qualys_result.clone())
                .filter(|r| !r.is_empty())
                .unwrap_or_else(|| "UNKNOWN".to_string()),
        ));
    }
    out
}

/// `CrowdStrike SUCCESS, Qualys FAILED`.
pub fn results_line(report: &HostReport, mode: AgentSet) -> String {
    agent_results(report, mode)
        .into_iter()
        .map(|(n, r)| format!("{n} {r}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Success needs the exit code **and** every requested agent reading
/// `SUCCESS` in the summary. Anything less is a failure or unconfirmed.
pub fn verdict(report: &HostReport, mode: AgentSet) -> Verdict {
    let Some(rc) = report.rc else {
        return Verdict::Unconfirmed(
            "no result marker in the output: the script may not have run to the end".to_string(),
        );
    };
    if rc != 0 {
        return Verdict::Failed(format!(
            "script exited {rc} ({})",
            results_line(report, mode)
        ));
    }
    if report.summary.is_none() {
        return Verdict::Unconfirmed(
            "script exited 0 but wrote no readable summary".to_string(),
        );
    }
    let bad: Vec<String> = agent_results(report, mode)
        .into_iter()
        .filter(|(_, r)| r != "SUCCESS")
        .map(|(n, r)| format!("{n} {r}"))
        .collect();
    if bad.is_empty() {
        Verdict::Succeeded
    } else {
        Verdict::Failed(bad.join(", "))
    }
}

/// Read `ssm describe-instance-information` output: is the instance online?
/// `Ok` carries the one-line description, `Err` the reason it is not usable.
pub fn ssm_online(json: &str) -> Result<String, String> {
    let v: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| format!("could not read the SSM instance information: {e}"))?;
    let Some(info) = v
        .get("InstanceInformationList")
        .and_then(|l| l.as_array())
        .and_then(|l| l.first())
    else {
        return Err("instance is not registered in SSM (no managed instance record)".to_string());
    };
    let get = |k: &str| info.get(k).and_then(|x| x.as_str()).unwrap_or("");
    let detail = format!(
        "agent_version={}, platform={} {}",
        get("AgentVersion"),
        get("PlatformName"),
        get("PlatformVersion")
    );
    match get("PingStatus") {
        "Online" => Ok(format!("SSM online ({})", detail.trim_end())),
        other => Err(format!(
            "SSM PingStatus={} ({})",
            if other.is_empty() { "Unknown" } else { other },
            detail.trim_end()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH: AgentSet = AgentSet { crowdstrike: true, qualys: true };
    const QUALYS: AgentSet = AgentSet { crowdstrike: false, qualys: true };
    const CROWDSTRIKE: AgentSet = AgentSet { crowdstrike: true, qualys: false };

    fn output(rc: i32, cs: &str, ql: &str) -> String {
        format!(
            "{MARKER_RC}={rc}\n{MARKER_HOST_LOG}=/home/ec2-user/logs/a.log\n\
             {MARKER_SUMMARY_PATH}=/home/ec2-user/logs/a.json\n{MARKER_SUMMARY_BEGIN}\n\
             {{\n  \"timestamp_utc\": \"t\",\n  \"mode\": \"both\",\n  \"dry_run\": false,\n  \
             \"stateramp\": false,\n  \"non_interactive\": true,\n  \"crowdstrike_result\": \"{cs}\",\n  \
             \"qualys_result\": \"{ql}\",\n  \"exit_code\": {rc}\n}}\n{MARKER_SUMMARY_END}\n\
             {MARKER_LOG_BEGIN}\n[2026-01-01 00:00:00] [INFO] hello\n\
             [2026-01-01 00:00:01] [ERROR] bad\n{MARKER_LOG_END}\n"
        )
    }

    #[test]
    fn the_script_is_compiled_in_and_cannot_close_the_heredoc() {
        assert!(REMEDIATE_SCRIPT.contains("remediate_crowdstrike"));
        assert!(
            !REMEDIATE_SCRIPT.lines().any(|l| l.trim_end() == "REMOTE_EOF"),
            "a line equal to REMOTE_EOF would end the wrapper's heredoc early"
        );
    }

    #[test]
    fn the_wrapper_carries_the_flags_the_dialog_chose() {
        let c = build_remote_command(QUALYS, true, true, "/data/logs").unwrap();
        assert!(c.contains("--qualys-only --continue-on-failure --stateramp --dry-run --non-interactive"));
        assert!(c.contains("LOG_DIR=\"/data/logs\""));
        let c = build_remote_command(BOTH, false, false, "").unwrap();
        assert!(c.contains("--both --continue-on-failure --non-interactive"));
        assert!(c.contains(&format!("LOG_DIR=\"{DEFAULT_HOST_LOG_DIR}\"")));
    }

    #[test]
    fn an_empty_selection_builds_nothing() {
        let none = AgentSet::default();
        assert!(none.is_empty());
        assert!(none.flag().is_none());
        assert!(build_remote_command(none, false, false, "").is_err());
        assert_eq!(BOTH.label(), "CrowdStrike and Qualys");
        assert_eq!(QUALYS.flag(), Some("--qualys-only"));
        assert_eq!(CROWDSTRIKE.flag(), Some("--crowdstrike-only"));
    }

    #[test]
    fn a_host_dir_that_is_not_plainly_safe_falls_back() {
        for bad in ["relative/dir", "/a b", "/a\"; rm -rf /; \"", "/x/../etc", "/a$(id)", "/"] {
            assert_eq!(safe_host_dir(bad), DEFAULT_HOST_LOG_DIR, "{bad}");
        }
        assert_eq!(safe_host_dir("/opt/logs/"), "/opt/logs");
    }

    #[test]
    fn the_wrapper_has_no_carriage_returns_and_reads_the_result_last() {
        let c = build_remote_command(BOTH, false, false, DEFAULT_HOST_LOG_DIR).unwrap();
        assert!(!c.contains('\r'));
        let rc = c.find(&format!("echo \"{MARKER_RC}")).unwrap();
        let tail = c.find("tail -c").unwrap();
        assert!(rc < tail, "markers must precede the bounded log tail");
        // The script's own output never goes to stdout, where it could push
        // the markers past the SSM cap.
        assert!(c.contains(">> \"$HOST_LOG\" 2>&1"));
        assert!(!c.contains("| tee"));
    }

    #[test]
    fn the_wrapped_command_fits_the_windows_command_line() {
        use base64::Engine;
        let c = build_remote_command(BOTH, true, true, DEFAULT_HOST_LOG_DIR).unwrap();
        let b64 = base64::engine::general_purpose::STANDARD.encode(c.as_bytes());
        let command = format!("echo {b64} | base64 -d | bash");
        assert!(
            command.len() < 26_000,
            "{} chars: CreateProcess allows 32,767 including the aws arguments",
            command.len()
        );
    }

    #[test]
    fn stateramp_is_the_profile_name_prefix() {
        assert!(is_stateramp_profile("srpc-jitney"));
        assert!(is_stateramp_profile("  SR-prod"));
        assert!(!is_stateramp_profile("cpm-pb-jitney"));
        assert!(!is_stateramp_profile(""));
    }

    #[test]
    fn a_clean_run_succeeds() {
        let r = parse_output(&output(0, "SUCCESS", "SUCCESS"));
        assert_eq!(r.rc, Some(0));
        assert_eq!(r.host_log, "/home/ec2-user/logs/a.log");
        assert_eq!(r.log_lines.len(), 2);
        assert_eq!(verdict(&r, BOTH), Verdict::Succeeded);
        assert_eq!(results_line(&r, BOTH), "CrowdStrike SUCCESS, Qualys SUCCESS");
    }

    #[test]
    fn only_the_requested_agents_are_judged() {
        let r = parse_output(&output(0, "SUCCESS", "NOT_RUN"));
        assert_eq!(verdict(&r, CROWDSTRIKE), Verdict::Succeeded);
        assert!(!verdict(&r, BOTH).is_success());
        assert_eq!(results_line(&r, CROWDSTRIKE), "CrowdStrike SUCCESS");
    }

    #[test]
    fn a_failed_agent_or_a_nonzero_exit_fails() {
        let r = parse_output(&output(1, "FAILED", "SUCCESS"));
        assert!(matches!(verdict(&r, BOTH), Verdict::Failed(_)));
        // Exit 0 with a failed agent in the summary must not read as success.
        let r = parse_output(&output(0, "SUCCESS", "FAILED"));
        assert_eq!(verdict(&r, BOTH), Verdict::Failed("Qualys FAILED".to_string()));
    }

    #[test]
    fn a_missing_marker_is_never_success() {
        let r = parse_output("some output with no markers\n");
        assert_eq!(r.rc, None);
        assert!(matches!(verdict(&r, BOTH), Verdict::Unconfirmed(_)));
        // rc but no summary.
        let r = parse_output(&format!("{MARKER_RC}=0\n"));
        assert!(matches!(verdict(&r, BOTH), Verdict::Unconfirmed(_)));
    }

    #[test]
    fn a_cut_log_still_yields_its_lines() {
        let r = parse_output(&format!("{MARKER_RC}=1\n{MARKER_LOG_BEGIN}\n[x] [INFO] a\n[x] [WARN] b"));
        assert_eq!(r.log_lines.len(), 2);
    }

    #[test]
    fn host_log_lines_are_classified_by_their_tag() {
        assert_eq!(classify_line("[2026-01-01 00:00:00] [ERROR] x"), LineLevel::Error);
        assert_eq!(classify_line("[2026-01-01 00:00:00] [WARN] x"), LineLevel::Warn);
        assert_eq!(classify_line("[2026-01-01 00:00:00] [INFO] x"), LineLevel::Info);
        assert_eq!(classify_line("Name : falcon-sensor"), LineLevel::Info);
    }

    #[test]
    fn ssm_online_reads_the_ping_status() {
        let on = r#"{"InstanceInformationList":[{"PingStatus":"Online","AgentVersion":"3.2","PlatformName":"Amazon Linux","PlatformVersion":"2"}]}"#;
        assert!(ssm_online(on).unwrap().contains("SSM online"));
        let off = on.replace("Online", "ConnectionLost");
        assert!(ssm_online(&off).unwrap_err().contains("ConnectionLost"));
        assert!(ssm_online(r#"{"InstanceInformationList":[]}"#)
            .unwrap_err()
            .contains("not registered"));
        assert!(ssm_online("not json").is_err());
    }
}
