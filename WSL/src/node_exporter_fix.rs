//! Node-exporter watcher: pure decisions (no I/O), like `grafana.rs`.
//!
//! Alert parsing, the claim rule, the per-incident occurrence cap and batching.
//! Spec: `docs/superpowers/specs/2026-11-30-node-exporter-watcher-design.md`.

use crate::alerts::Alert;
use crate::features::{
    GrafanaFeature, NodeExporterFixFeature, ReaperFeature, UnhealthyHostFeature,
};
use crate::{disk_grow, grafana, reaper, unhealthy_host};
use std::collections::HashMap;

/// Blank needle matches nothing (an empty string is a substring of everything).
fn contains_ci(hay: &str, needle: &str) -> bool {
    let n = needle.trim();
    if n.is_empty() {
        return false;
    }
    hay.to_ascii_lowercase().contains(&n.to_ascii_lowercase())
}

/// Title match only; the title comes with the list payload.
pub fn identifies(alert: &Alert, cfg: &NodeExporterFixFeature) -> bool {
    cfg.title_contains
        .iter()
        .any(|t| contains_ci(&alert.message, t))
}

/// Ours to act on: identified, and not claimed by an earlier watcher
/// (reaper > unhealthy host > Grafana > disk utilization > this one).
pub fn claims(
    alert: &Alert,
    cfg: &NodeExporterFixFeature,
    reaper_cfg: &ReaperFeature,
    unhealthy_cfg: &UnhealthyHostFeature,
    grafana_cfg: &GrafanaFeature,
) -> bool {
    identifies(alert, cfg)
        && !reaper::identifies(alert, reaper_cfg)
        && !unhealthy_host::identifies(alert, unhealthy_cfg)
        && !grafana::identifies(alert, grafana_cfg)
        && !disk_grow::identifies(alert)
}

/// What the alert says it is about. `Instance ID` is deliberately absent: the
/// feed serves it as an unrendered template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject {
    pub app: String,
    pub env: String,
    pub region: String,
    pub account_number: String,
}

fn value_unusable(v: &str) -> bool {
    v.trim().is_empty() || v.contains(['{', '}', '%', '<', '>'])
}

/// First `Key: value` line in `text` (key case-insensitive, split on the
/// first colon only).
fn line_value(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case(key) {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

fn field(alert: &Alert, key: &str) -> Result<String, String> {
    let v = line_value(&alert.description, key)
        .or_else(|| line_value(&alert.tags.join("\n"), key))
        .ok_or_else(|| format!("alert has no '{key}' line"))?;
    if value_unusable(&v) {
        return Err(format!("'{key}' is blank or unrendered: {v:?}"));
    }
    Ok(v)
}

/// `Account: name (123456789012)` -> the number in the last parentheses.
fn account_number(v: &str) -> Option<String> {
    let open = v.rfind('(')?;
    let close = v[open..].find(')')? + open;
    let n = v[open + 1..close].trim();
    (!n.is_empty() && n.chars().all(|c| c.is_ascii_digit())).then(|| n.to_string())
}

pub fn parse_subject(alert: &Alert) -> Result<Subject, String> {
    let app = field(alert, "Application")?;
    let env = field(alert, "Environment")?;
    let region = field(alert, "Region")?;
    let account = field(alert, "Account")?;
    let account_number = account_number(&account)
        .ok_or_else(|| format!("'Account' carries no number in parentheses: {account:?}"))?;
    Ok(Subject {
        app,
        env,
        region,
        account_number,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathKind {
    /// ASG application: refresh the group.
    Refresh,
    /// Everything else: run the playbook.
    Playbook,
}

pub fn path_for(app: &str, cfg: &NodeExporterFixFeature) -> PathKind {
    let a = app.trim();
    if !a.is_empty()
        && cfg
            .refresh_applications
            .iter()
            .any(|r| r.trim().eq_ignore_ascii_case(a))
    {
        PathKind::Refresh
    } else {
        PathKind::Playbook
    }
}

/// `ENV|app`, env upper-cased and app lower-cased.
pub fn incident_key(s: &Subject) -> String {
    format!(
        "{}|{}",
        s.env.trim().to_ascii_uppercase(),
        s.app.trim().to_ascii_lowercase()
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admit {
    Accept,
    LeaveAlone,
}

/// Start times per incident key, for the per-window cap.
#[derive(Debug, Default)]
pub struct Occurrences {
    starts: HashMap<String, Vec<u64>>,
}

impl Occurrences {
    /// Prunes starts older than the window. `Accept` records `now_ms`;
    /// `LeaveAlone` records nothing, or the window would never age out.
    pub fn admit(&mut self, key: &str, now_ms: u64, max: usize, window_ms: u64) -> Admit {
        let v = self.starts.entry(key.to_string()).or_default();
        v.retain(|&t| now_ms.saturating_sub(t) <= window_ms);
        if v.len() >= max {
            return Admit::LeaveAlone;
        }
        v.push(now_ms);
        Admit::Accept
    }
}

/// Sorted by id, chunks of `size` (0 is treated as 5).
pub fn batches(ids: &[String], size: usize) -> Vec<Vec<String>> {
    let size = if size == 0 { 5 } else { size };
    let mut sorted = ids.to_vec();
    sorted.sort();
    sorted.chunks(size).map(|c| c.to_vec()).collect()
}

/// Read-only health probe, run on the box over SSM.
pub const PROBE_SCRIPT: &str = include_str!("../assets/scripts/node_exporter_probe.sh");

/// The six checks, in the order the script reports them.
pub const CHECKS: [&str; 6] = ["binary", "service", "unit", "port", "cron", "metrics"];

/// Only these may reach the shell inside the single-quoted `NE_VERSION`.
fn version_is_safe(v: &str) -> bool {
    v.len() <= 32
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
}

/// The script with its two settings prepended. A version carrying anything
/// but `[A-Za-z0-9._+-]` is dropped to blank (which only skips the version
/// comparison); the window is at least a minute.
pub fn probe_command(version: &str, fresh_mins: u64) -> String {
    let v = version.trim();
    let v = if version_is_safe(v) { v } else { "" };
    format!(
        "NE_VERSION='{v}'\nNE_FRESH_MINS={}\n{PROBE_SCRIPT}",
        fresh_mins.max(1)
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Health {
    Healthy,
    /// Names of the checks that failed, in script order.
    Unhealthy(Vec<String>),
    /// Anything unread. Never a pass.
    Unknown,
}

/// Markers are matched as whole lines, so the echoed command is not a result.
pub fn parse_probe(output: &str) -> Health {
    let lines: Vec<&str> = output.lines().map(|l| l.trim()).collect();
    let has = |m: &str| lines.iter().any(|l| *l == m);
    let failed: Vec<String> = CHECKS
        .iter()
        .filter(|c| has(&format!("__NE_{c}_FAIL__")))
        .map(|c| c.to_string())
        .collect();
    if !failed.is_empty() {
        return Health::Unhealthy(failed);
    }
    let all_ok = CHECKS.iter().all(|c| has(&format!("__NE_{c}_OK__")));
    if all_ok && has("__NE_DONE__") {
        Health::Healthy
    } else {
        Health::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: u64 = 3_600_000;

    fn alert(msg: &str, desc: &str) -> Alert {
        Alert {
            message: msg.into(),
            description: desc.into(),
            ..Default::default()
        }
    }

    fn cfg() -> NodeExporterFixFeature {
        NodeExporterFixFeature {
            title_contains: vec!["node_exporter".into()],
            refresh_applications: vec!["grafana".into(), "UAA".into()],
            ..Default::default()
        }
    }

    const DESC: &str = "Application: Cassandra\nEnvironment: Dev1\nRegion: us-east-1\nAccount: my-acct (123456789012)\nInstance ID: {{ $labels.instance }}";

    #[test]
    fn parse_subject_reads_the_description() {
        let s = parse_subject(&alert("t", DESC)).unwrap();
        assert_eq!(s.app, "Cassandra");
        assert_eq!(s.env, "Dev1");
        assert_eq!(s.region, "us-east-1");
        assert_eq!(s.account_number, "123456789012");
    }

    #[test]
    fn parse_subject_falls_back_to_tags() {
        let mut a = alert("t", "Application: Cassandra\nRegion: us-east-1\nAccount: x (123456789012)");
        a.tags = vec!["Environment: Dev1".into()];
        assert_eq!(parse_subject(&a).unwrap().env, "Dev1");
    }

    #[test]
    fn parse_subject_refuses_an_unrendered_template() {
        let d = DESC.replace("Dev1", "{{ $labels.env }}");
        assert!(parse_subject(&alert("t", &d)).is_err());
        let d = DESC.replace("Cassandra", "");
        assert!(parse_subject(&alert("t", &d)).is_err());
        let d = DESC.replace("us-east-1", "%region%");
        assert!(parse_subject(&alert("t", &d)).is_err());
    }

    #[test]
    fn identifies_is_case_insensitive_and_blank_entry_matches_nothing() {
        let a = alert("Missing NODE_EXPORTER on host", "");
        assert!(identifies(&a, &cfg()));
        let mut c = cfg();
        c.title_contains = vec!["".into(), "  ".into()];
        assert!(!identifies(&a, &c));
    }

    #[test]
    fn claims_yields_to_earlier_watchers() {
        let a = alert("Missing node_exporter", "");
        let (r, u, g) = (
            ReaperFeature::default(),
            UnhealthyHostFeature::default(),
            GrafanaFeature::default(),
        );
        assert!(claims(&a, &cfg(), &r, &u, &g));
        let mut g2 = GrafanaFeature::default();
        g2.title_contains = vec!["node_exporter".into()];
        assert!(!claims(&a, &cfg(), &r, &u, &g2));
        let d = alert("[EC2]: dev1-Cassandra-100-DiskUtilization node_exporter", "");
        assert!(!claims(&d, &cfg(), &r, &u, &g));
    }

    #[test]
    fn path_for_matches_asg_apps_case_insensitively() {
        assert_eq!(path_for("Grafana", &cfg()), PathKind::Refresh);
        assert_eq!(path_for("uaa", &cfg()), PathKind::Refresh);
        assert_eq!(path_for("Cassandra", &cfg()), PathKind::Playbook);
        assert_eq!(path_for("", &cfg()), PathKind::Playbook);
    }

    #[test]
    fn incident_key_folds_case() {
        let mk = |e: &str, a: &str| Subject {
            app: a.into(),
            env: e.into(),
            region: "r".into(),
            account_number: "1".into(),
        };
        assert_eq!(incident_key(&mk("dev1", "Cassandra")), "DEV1|cassandra");
        assert_eq!(incident_key(&mk("DEV1", "CASSANDRA")), incident_key(&mk("dev1", "cassandra")));
    }

    #[test]
    fn admit_accepts_twice_then_leaves_alone_then_ages_out() {
        let mut o = Occurrences::default();
        let w = 24 * H;
        assert_eq!(o.admit("k", 0, 2, w), Admit::Accept);
        assert_eq!(o.admit("k", H, 2, w), Admit::Accept);
        assert_eq!(o.admit("k", 2 * H, 2, w), Admit::LeaveAlone);
        assert_eq!(o.admit("k", w + 1, 2, w), Admit::Accept);
    }

    #[test]
    fn admit_with_max_one_leaves_second_alone() {
        let mut o = Occurrences::default();
        assert_eq!(o.admit("k", 0, 1, 24 * H), Admit::Accept);
        assert_eq!(o.admit("k", H, 1, 24 * H), Admit::LeaveAlone);
        assert_eq!(o.admit("other", H, 1, 24 * H), Admit::Accept);
    }

    #[test]
    fn left_alone_is_not_recorded() {
        let mut o = Occurrences::default();
        let w = 24 * H;
        assert_eq!(o.admit("k", 0, 1, w), Admit::Accept);
        for i in 1..20 {
            assert_eq!(o.admit("k", i * H, 1, w), Admit::LeaveAlone);
        }
        assert_eq!(o.admit("k", w + 1, 1, w), Admit::Accept);
    }

    #[test]
    fn batches_of_five() {
        let ids = |n: usize| -> Vec<String> { (0..n).rev().map(|i| format!("i-{i:02}")).collect() };
        let b = batches(&ids(11), 5);
        assert_eq!(b.iter().map(|x| x.len()).collect::<Vec<_>>(), vec![5, 5, 1]);
        assert_eq!(b[0][0], "i-00");
        assert_eq!(batches(&ids(5), 5).len(), 1);
        assert!(batches(&[], 5).is_empty());
        assert_eq!(batches(&ids(6), 0).len(), 2);
    }

    const ALL_OK: &str = "__NE_binary_OK__\n__NE_service_OK__\n__NE_unit_OK__\n__NE_port_OK__\n__NE_cron_OK__\n__NE_metrics_OK__\n__NE_DONE__\n";

    #[test]
    fn a_full_pass_output_is_healthy() {
        assert_eq!(parse_probe(ALL_OK), Health::Healthy);
    }

    #[test]
    fn any_missing_marker_is_unknown_never_healthy() {
        assert_eq!(parse_probe(""), Health::Unknown);
        for name in CHECKS {
            let out = ALL_OK.replace(&format!("__NE_{name}_OK__\n"), "");
            assert_eq!(parse_probe(&out), Health::Unknown, "without {name}");
        }
        // A cut-off run with no done marker is not a pass either.
        assert_eq!(parse_probe(&ALL_OK.replace("__NE_DONE__\n", "")), Health::Unknown);
        // The echoed command line is not a result: markers match whole lines.
        assert_eq!(
            parse_probe("v=OK; echo __NE_binary_OK__ __NE_service_OK__"),
            Health::Unknown
        );
    }

    #[test]
    fn a_failed_check_names_the_check() {
        let out = ALL_OK.replace("__NE_cron_OK__", "__NE_cron_FAIL__");
        assert_eq!(parse_probe(&out), Health::Unhealthy(vec!["cron".to_string()]));
        let out = out.replace("__NE_port_OK__", "__NE_port_FAIL__");
        assert_eq!(
            parse_probe(&out),
            Health::Unhealthy(vec!["port".to_string(), "cron".to_string()])
        );
    }

    #[test]
    fn a_fail_wins_over_a_missing_marker() {
        assert_eq!(
            parse_probe("__NE_unit_FAIL__\n"),
            Health::Unhealthy(vec!["unit".to_string()])
        );
    }

    fn executable_lines() -> Vec<String> {
        PROBE_SCRIPT
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .collect()
    }

    #[test]
    fn the_probe_script_changes_nothing_on_the_box() {
        let body = executable_lines().join("\n");
        for verb in [
            "systemctl start", "systemctl stop", "systemctl restart",
            "systemctl enable", "systemctl disable", "systemctl daemon-reload",
            "service node_exporter", "crontab -e", "crontab -r", "crontab -l -", "rm ", "mv ",
            "cp ", "chmod", "chown", "touch", "tee", "sed -i", "kill", "yum",
            "apt", "dnf", "pip", "curl", "wget", "mkdir",
        ] {
            assert!(!body.contains(verb), "the probe must not run {verb}");
        }
        for l in executable_lines() {
            let stripped = l.replace("2>&1", "").replace("2>/dev/null", "").replace("> /dev/null", "");
            assert!(!stripped.contains('>'), "the probe must not redirect: {l}");
        }
    }

    #[test]
    fn the_probe_markers_are_assembled_at_run_time() {
        for name in CHECKS {
            for v in ["OK", "FAIL"] {
                assert!(
                    !PROBE_SCRIPT.contains(&format!("__NE_{name}_{v}__")),
                    "literal marker {name} {v} in the script"
                );
            }
        }
        assert!(!PROBE_SCRIPT.contains("__NE_DONE__"));
        assert!(PROBE_SCRIPT.contains("__NE_${"));
    }

    #[test]
    fn the_probe_never_curls_port_9100() {
        // The exporter serves TLS behind a web config; a plain request fails
        // on a healthy box. Ownership of the listener is the check.
        assert!(!PROBE_SCRIPT.contains("curl"));
        assert!(!PROBE_SCRIPT.contains("wget"));
        assert!(PROBE_SCRIPT.contains("ss -tlnp"));
    }

    #[test]
    fn the_probe_never_prints_the_crontab() {
        for l in executable_lines() {
            if l.contains("crontab -l") {
                assert!(l.contains("grep -q") || l.contains("grep -c") || l.contains("$("), "{l}");
            }
        }
    }

    #[test]
    fn probe_command_prepends_the_assignments() {
        let c = probe_command("1.8.2", 15);
        assert!(c.starts_with("NE_VERSION='1.8.2'\nNE_FRESH_MINS=15\n"), "{c}");
        assert!(c.ends_with(PROBE_SCRIPT));
        let blank = probe_command("", 15);
        assert!(blank.starts_with("NE_VERSION=''\n"));
    }

    #[test]
    fn probe_command_refuses_a_version_with_shell_characters() {
        for bad in ["1.0; rm -rf /", "$(id)", "a b", "1.0'x", "`id`", "1\n2", "a|b"] {
            let c = probe_command(bad, 15);
            assert!(!c.contains(bad), "{bad:?} leaked into {c}");
            assert!(c.starts_with("NE_VERSION=''\n"), "{c}");
        }
    }

    #[test]
    fn a_zero_freshness_window_is_clamped_to_one_minute() {
        assert!(probe_command("1.0", 0).contains("NE_FRESH_MINS=1\n"));
    }
}
