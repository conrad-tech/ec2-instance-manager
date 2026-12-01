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
    let has = |m: &str| lines.contains(&m);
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

// ---------------------------------------------------------------------------
// Incident state machine (pure: every clock is a `now_ms` parameter)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Timing {
    pub settle_ms: u64,
    pub refresh_ceiling_ms: u64,
    pub batch_size: usize,
    pub window_ms: u64,
    pub max_playbook: usize,
    pub max_refresh: usize,
}

impl Timing {
    pub fn from_feature(f: &NodeExporterFixFeature) -> Self {
        Timing {
            settle_ms: f.settle_mins.saturating_mul(60_000),
            refresh_ceiling_ms: f.refresh_ceiling_mins.saturating_mul(60_000),
            batch_size: f.batch_size,
            window_ms: f.occurrence_window_mins.saturating_mul(60_000),
            max_playbook: f.max_occurrences,
            max_refresh: f.refresh_max_occurrences,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Begin {
    Started,
    /// Another alert for an incident already running; not counted.
    Duplicate,
    /// Over the per-window cap; nothing recorded, nothing to do.
    LeaveAlone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchNext {
    Next,
    Retry,
    Verify,
    Escalate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    ReReadAlert { key: String },
    ReProbe { key: String, ids: Vec<String> },
    EscalateRefreshCeiling { key: String },
}

#[derive(Debug)]
struct Incident {
    alert_id: String,
    duplicates: Vec<String>,
    batches: Vec<Vec<String>>,
    idx: usize,
    retried: bool,
    dropped: bool,
    fixed: Vec<String>,
    settle_deadline: Option<u64>,
    reread_sent: bool,
    reprobe_armed: bool,
    reprobe_sent: bool,
    refresh_started_at: Option<u64>,
    refresh_done: bool,
    ceiling_sent: bool,
    /// Set once, by whichever path escalates first; nothing acts after it.
    escalated: bool,
    /// Edge for the caller (`take_escalation`); not set by the ceiling step,
    /// whose `Step` is its own signal.
    escalation_pending: bool,
}

#[derive(Debug)]
pub struct NodeExporterState {
    timing: Timing,
    occ: Occurrences,
    running: std::collections::BTreeMap<String, Incident>,
}

impl NodeExporterState {
    pub fn new(timing: Timing) -> Self {
        Self { timing, occ: Occurrences::default(), running: Default::default() }
    }

    pub fn is_running(&self, key: &str) -> bool {
        self.running.contains_key(key)
    }

    /// Alert ids that arrived while the incident ran (acknowledged, not counted).
    pub fn duplicate_alert_ids(&self, key: &str) -> Vec<String> {
        self.running.get(key).map(|i| i.duplicates.clone()).unwrap_or_default()
    }

    pub fn begin(&mut self, alert_id: &str, key: &str, path: PathKind, now_ms: u64) -> Begin {
        if let Some(inc) = self.running.get_mut(key) {
            inc.duplicates.push(alert_id.to_string());
            return Begin::Duplicate;
        }
        let max = match path {
            PathKind::Playbook => self.timing.max_playbook,
            PathKind::Refresh => self.timing.max_refresh,
        };
        match self.occ.admit(key, now_ms, max, self.timing.window_ms) {
            Admit::LeaveAlone => Begin::LeaveAlone,
            Admit::Accept => {
                self.running.insert(
                    key.to_string(),
                    Incident {
                        alert_id: alert_id.to_string(),
                        duplicates: Vec::new(),
                        batches: Vec::new(),
                        idx: 0,
                        retried: false,
                        dropped: false,
                        fixed: Vec::new(),
                        settle_deadline: None,
                        reread_sent: false,
                        reprobe_armed: false,
                        reprobe_sent: false,
                        refresh_started_at: None,
                        refresh_done: false,
                        ceiling_sent: false,
                        escalated: false,
                        escalation_pending: false,
                    },
                );
                Begin::Started
            }
        }
    }

    /// The owning alert id of a running incident.
    pub fn owner(&self, key: &str) -> Option<&str> {
        self.running.get(key).map(|i| i.alert_id.as_str())
    }

    /// Splits the unhealthy ids into batches. With an empty set there is
    /// nothing to deploy; the caller then calls `start_settle`.
    pub fn set_unhealthy(&mut self, key: &str, ids: &[String]) {
        let size = self.timing.batch_size;
        if let Some(i) = self.running.get_mut(key) {
            i.batches = batches(ids, size);
            i.idx = 0;
            i.retried = false;
            i.dropped = false;
        }
    }

    /// Starts the settle wait with no deployment (all hosts were healthy).
    pub fn start_settle(&mut self, key: &str, now_ms: u64) {
        let settle = self.timing.settle_ms;
        if let Some(i) = self.running.get_mut(key) {
            i.settle_deadline = Some(now_ms.saturating_add(settle));
        }
    }

    /// The batch to deploy now (the same one again after a `Retry`).
    pub fn next_batch(&mut self, key: &str) -> Option<Vec<String>> {
        let i = self.running.get_mut(key)?;
        if i.dropped {
            return None;
        }
        let b = i.batches.get(i.idx)?.clone();
        for id in &b {
            if !i.fixed.contains(id) {
                i.fixed.push(id.clone());
            }
        }
        Some(b)
    }

    pub fn batch_done(&mut self, key: &str, clean: bool, now_ms: u64) -> BatchNext {
        let settle = self.timing.settle_ms;
        let Some(i) = self.running.get_mut(key) else {
            return BatchNext::Escalate;
        };
        if i.escalated {
            return BatchNext::Escalate;
        }
        if !clean {
            if i.retried {
                i.dropped = true;
                i.escalated = true;
                i.escalation_pending = true;
                return BatchNext::Escalate;
            }
            i.retried = true;
            return BatchNext::Retry;
        }
        i.retried = false;
        i.idx += 1;
        if i.idx >= i.batches.len() {
            i.settle_deadline = Some(now_ms.saturating_add(settle));
            BatchNext::Verify
        } else {
            BatchNext::Next
        }
    }

    pub fn refresh_started(&mut self, key: &str, groups: &[String], now_ms: u64) {
        if let Some(i) = self.running.get_mut(key) {
            i.refresh_started_at = Some(now_ms);
            i.fixed = groups.to_vec();
        }
    }

    /// `ok == false` marks the incident for escalation (`take_escalation`);
    /// `ok == true` starts the settle timer.
    pub fn refresh_finished(&mut self, key: &str, ok: bool, now_ms: u64) {
        let settle = self.timing.settle_ms;
        if let Some(i) = self.running.get_mut(key) {
            if i.escalated {
                return; // already escalated (e.g. at the ceiling): nothing more
            }
            i.refresh_done = true;
            if ok {
                i.settle_deadline = Some(now_ms.saturating_add(settle));
            } else {
                i.escalated = true;
                i.escalation_pending = true;
            }
        }
    }

    /// Edge: true exactly once after a double batch failure or a failed
    /// refresh, then false. (The ceiling is signalled by its `Step`.)
    pub fn take_escalation(&mut self, key: &str) -> bool {
        match self.running.get_mut(key) {
            Some(i) if i.escalation_pending => {
                i.escalation_pending = false;
                true
            }
            _ => false,
        }
    }

    /// Level: this incident has escalated by any path.
    pub fn is_escalated(&self, key: &str) -> bool {
        self.running.get(key).map(|i| i.escalated).unwrap_or(false)
    }

    /// The re-read found the alert still open: arm the re-probe.
    pub fn alert_still_open(&mut self, key: &str) {
        if let Some(i) = self.running.get_mut(key) {
            i.reprobe_armed = true;
        }
    }

    /// Steps now due, each returned once.
    pub fn due(&mut self, now_ms: u64) -> Vec<Step> {
        let ceiling = self.timing.refresh_ceiling_ms;
        let mut out = Vec::new();
        for (key, i) in self.running.iter_mut() {
            if i.escalated {
                continue;
            }
            if let Some(t) = i.refresh_started_at {
                if !i.refresh_done && !i.ceiling_sent && now_ms.saturating_sub(t) >= ceiling {
                    i.ceiling_sent = true;
                    i.escalated = true;
                    out.push(Step::EscalateRefreshCeiling { key: key.clone() });
                    continue;
                }
            }
            if let Some(d) = i.settle_deadline {
                if !i.reread_sent && now_ms >= d {
                    i.reread_sent = true;
                    out.push(Step::ReReadAlert { key: key.clone() });
                    continue;
                }
            }
            if i.reprobe_armed && !i.reprobe_sent {
                i.reprobe_sent = true;
                out.push(Step::ReProbe { key: key.clone(), ids: i.fixed.clone() });
            }
        }
        out
    }

    /// Frees the key; occurrence history is kept.
    pub fn finish(&mut self, key: &str) {
        self.running.remove(key);
    }

    pub fn fixed_ids(&self, key: &str) -> Vec<String> {
        self.running.get(key).map(|i| i.fixed.clone()).unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------
// Helpers for the GUI poll thread (pure: JSON in, decisions out)
// ---------------------------------------------------------------------------

/// Is `env` one of `allowed` (trimmed, case-insensitive)? An empty list
/// allows nothing (fail closed) and a blank entry names nothing.
pub fn environment_allowed(env: &str, allowed: &[String]) -> bool {
    let e = env.trim();
    !e.is_empty()
        && allowed
            .iter()
            .map(|a| a.trim())
            .any(|a| !a.is_empty() && a.eq_ignore_ascii_case(e))
}

/// A value that may reach a shell or an `aws` argument: whitelisted, never
/// escaped. Letters, digits, `.`, `-`, `_`; 1-64 characters.
pub fn is_safe_token(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 64
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// An AWS region name as the alert states it (`us-east-1`): lower-case
/// letters, digits and `-`, with at least one `-`. Anything else never
/// reaches `--region`.
pub fn is_safe_region(v: &str) -> bool {
    (5..=32).contains(&v.len())
        && v.contains('-')
        && !v.starts_with('-')
        && v.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn is_instance_id(v: &str) -> bool {
    v.strip_prefix("i-")
        .map(|h| (8..=17).contains(&h.len()) && h.chars().all(|c| c.is_ascii_hexdigit()))
        .unwrap_or(false)
}

/// The running instances in a `describe-instances` reply whose
/// `ApplicationName` equals `app` and `MMODAL_ENV` equals `env`, both
/// case-insensitively (tags drift in case). Sorted, deduplicated; a malformed
/// id is dropped. A reply that cannot be read is an `Err`, never an empty list:
/// "no instances" escalates on its own and must not be mistaken for "could not
/// tell". A blank `app` or `env` names nothing.
pub fn parse_tagged_instances(raw: &str, app: &str, env: &str) -> Result<Vec<String>, String> {
    let v: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("instance listing is not JSON: {e}"))?;
    let reservations = v
        .get("Reservations")
        .and_then(|r| r.as_array())
        .ok_or_else(|| "instance listing carries no Reservations".to_string())?;
    let (app, env) = (app.trim(), env.trim());
    if app.is_empty() || env.is_empty() {
        return Ok(Vec::new());
    }
    let mut out: Vec<String> = Vec::new();
    for inst in reservations
        .iter()
        .filter_map(|r| r.get("Instances").and_then(|i| i.as_array()))
        .flatten()
    {
        let id = inst.get("InstanceId").and_then(|x| x.as_str()).unwrap_or("");
        if !is_instance_id(id) {
            continue;
        }
        let running = inst
            .get("State")
            .and_then(|s| s.get("Name"))
            .and_then(|n| n.as_str())
            .map(|n| n == "running")
            .unwrap_or(false);
        if !running {
            continue;
        }
        let tag = |key: &str| -> Option<String> {
            inst.get("Tags")?.as_array()?.iter().find_map(|t| {
                (t.get("Key")?.as_str()? == key)
                    .then(|| t.get("Value").and_then(|v| v.as_str()).unwrap_or("").trim().to_string())
            })
        };
        let app_ok = tag("ApplicationName").is_some_and(|a| a.eq_ignore_ascii_case(app));
        let env_ok = tag("MMODAL_ENV").is_some_and(|e| e.eq_ignore_ascii_case(env));
        if app_ok && env_ok && !out.iter().any(|o| o == id) {
            out.push(id.to_string());
        }
    }
    out.sort();
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefreshOverall {
    /// Something is still running, or a status could not be read.
    Waiting,
    /// Every group's refresh reported `Successful`.
    Successful,
    /// A group's refresh ended any other way; names it.
    Failed(String),
}

/// The refreshes of one incident taken together: `(group, status)` with
/// `None` for a status that could not be read. Any terminal non-success fails
/// the lot at once; an unreadable one is still waiting (the refresh ceiling
/// bounds that), never finished.
pub fn refresh_overall(statuses: &[(String, Option<String>)]) -> RefreshOverall {
    const TERMINAL_BAD: [&str; 4] = ["Failed", "Cancelled", "RollbackFailed", "RollbackSuccessful"];
    for (group, status) in statuses {
        if let Some(s) = status {
            if TERMINAL_BAD.contains(&s.as_str()) {
                return RefreshOverall::Failed(format!("instance refresh of {group} ended {s}"));
            }
        }
    }
    if !statuses.is_empty()
        && statuses
            .iter()
            .all(|(_, s)| s.as_deref() == Some("Successful"))
    {
        RefreshOverall::Successful
    } else {
        RefreshOverall::Waiting
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- incident state machine ----
    fn timing() -> Timing {
        Timing {
            settle_ms: 12 * 60_000,
            refresh_ceiling_ms: 45 * 60_000,
            batch_size: 2,
            window_ms: 24 * H,
            max_playbook: 2,
            max_refresh: 1,
        }
    }
    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_duplicate_while_running_is_not_counted() {
        let mut st = NodeExporterState::new(timing());
        assert_eq!(st.begin("a1", "DEV1|x", PathKind::Playbook, 0), Begin::Started);
        assert_eq!(st.begin("a2", "DEV1|x", PathKind::Playbook, 1), Begin::Duplicate);
        assert_eq!(st.begin("a3", "DEV1|x", PathKind::Playbook, 2), Begin::Duplicate);
        assert_eq!(st.duplicate_alert_ids("DEV1|x"), ids(&["a2", "a3"]));
        st.finish("DEV1|x");
        // only one start was recorded, so a second is still accepted
        assert_eq!(st.begin("a4", "DEV1|x", PathKind::Playbook, 3), Begin::Started);
    }

    #[test]
    fn third_playbook_incident_is_left_alone_and_second_refresh_incident_is_left_alone() {
        let mut st = NodeExporterState::new(timing());
        for i in 0..2 {
            assert_eq!(st.begin("a", "P|app", PathKind::Playbook, i), Begin::Started);
            st.finish("P|app");
        }
        assert_eq!(st.begin("a", "P|app", PathKind::Playbook, 5), Begin::LeaveAlone);
        assert_eq!(st.begin("r", "P|grafana", PathKind::Refresh, 0), Begin::Started);
        st.finish("P|grafana");
        assert_eq!(st.begin("r", "P|grafana", PathKind::Refresh, 9), Begin::LeaveAlone);
        // a left-alone alert starts nothing
        assert!(st.next_batch("P|grafana").is_none());
    }

    #[test]
    fn a_failed_batch_retries_once_then_escalates_and_stops_remaining_batches() {
        let mut st = NodeExporterState::new(timing());
        st.begin("a", "K", PathKind::Playbook, 0);
        st.set_unhealthy("K", &ids(&["i-5", "i-1", "i-3", "i-2", "i-4"]));
        assert_eq!(st.next_batch("K"), Some(ids(&["i-1", "i-2"])));
        assert_eq!(st.batch_done("K", false, 10), BatchNext::Retry);
        assert_eq!(st.next_batch("K"), Some(ids(&["i-1", "i-2"])));
        assert_eq!(st.batch_done("K", false, 20), BatchNext::Escalate);
        assert!(st.next_batch("K").is_none());
        assert!(st.due(10_000_000).is_empty());
    }

    #[test]
    fn a_clean_run_starts_the_twelve_minute_settle_at_the_last_batch() {
        let mut st = NodeExporterState::new(timing());
        st.begin("a", "K", PathKind::Playbook, 0);
        st.set_unhealthy("K", &ids(&["i-1", "i-2", "i-3"]));
        assert!(st.next_batch("K").is_some());
        assert_eq!(st.batch_done("K", true, 1_000), BatchNext::Next);
        assert!(st.next_batch("K").is_some());
        // a retry that passes counts as clean
        assert_eq!(st.batch_done("K", false, 2_000), BatchNext::Retry);
        assert!(st.next_batch("K").is_some());
        assert_eq!(st.batch_done("K", true, 100_000), BatchNext::Verify);
        assert!(st.due(100_000 + 12 * 60_000 - 1).is_empty());
        assert_eq!(
            st.due(100_000 + 12 * 60_000),
            vec![Step::ReReadAlert { key: "K".into() }]
        );
        assert!(st.due(100_000 + 13 * 60_000).is_empty(), "returned once");
    }

    #[test]
    fn the_reprobe_covers_only_the_fixed_hosts() {
        let mut st = NodeExporterState::new(timing());
        st.begin("a", "K", PathKind::Playbook, 0);
        st.set_unhealthy("K", &ids(&["i-1", "i-2", "i-3"]));
        st.next_batch("K");
        st.batch_done("K", true, 1);
        st.next_batch("K");
        st.batch_done("K", true, 2);
        assert_eq!(st.fixed_ids("K"), ids(&["i-1", "i-2", "i-3"]));
        let t = 2 + 12 * 60_000;
        assert_eq!(st.due(t).len(), 1);
        st.alert_still_open("K");
        assert_eq!(
            st.due(t + 1),
            vec![Step::ReProbe { key: "K".into(), ids: ids(&["i-1", "i-2", "i-3"]) }]
        );
        assert!(st.due(t + 2).is_empty());
    }

    #[test]
    fn a_refresh_that_never_finishes_escalates_at_the_ceiling() {
        let mut st = NodeExporterState::new(timing());
        st.begin("a", "K", PathKind::Refresh, 0);
        st.refresh_started("K", &ids(&["g1"]), 1_000);
        assert!(st.due(1_000 + 45 * 60_000 - 1).is_empty());
        assert_eq!(
            st.due(1_000 + 45 * 60_000),
            vec![Step::EscalateRefreshCeiling { key: "K".into() }]
        );
        assert!(st.due(1_000 + 46 * 60_000).is_empty());
        // a finished refresh settles instead, and a failed one needs escalation
        let mut st = NodeExporterState::new(timing());
        st.begin("a", "K", PathKind::Refresh, 0);
        st.refresh_started("K", &ids(&["g1"]), 0);
        st.refresh_finished("K", true, 600_000);
        assert!(!st.is_escalated("K"));
        assert!(st.due(600_000 + 720_000 - 1).is_empty());
        assert_eq!(
            st.due(600_000 + 720_000),
            vec![Step::ReReadAlert { key: "K".into() }]
        );
        let mut st = NodeExporterState::new(timing());
        st.begin("a", "K", PathKind::Refresh, 0);
        st.refresh_started("K", &ids(&["g1"]), 0);
        st.refresh_finished("K", false, 5);
        assert!(st.take_escalation("K"));
        assert!(!st.take_escalation("K"));
    }

    fn at_ceiling() -> NodeExporterState {
        let mut st = NodeExporterState::new(timing());
        st.begin("a", "K", PathKind::Refresh, 0);
        st.refresh_started("K", &ids(&["g1"]), 0);
        assert_eq!(st.due(45 * 60_000).len(), 1);
        st
    }

    #[test]
    fn ceiling_then_a_late_failed_refresh_does_not_escalate_again() {
        let mut st = at_ceiling();
        st.refresh_finished("K", false, 46 * 60_000);
        assert!(!st.take_escalation("K"));
        assert!(st.due(10_000_000).is_empty());
    }

    #[test]
    fn ceiling_then_a_late_ok_refresh_starts_no_settle_and_no_step() {
        let mut st = at_ceiling();
        st.refresh_finished("K", true, 46 * 60_000);
        assert!(!st.take_escalation("K"));
        assert!(st.due(100_000_000).is_empty());
    }

    #[test]
    fn double_batch_failure_escalates_exactly_once() {
        let mut st = NodeExporterState::new(timing());
        st.begin("a", "K", PathKind::Playbook, 0);
        st.set_unhealthy("K", &ids(&["i-1"]));
        st.next_batch("K");
        st.batch_done("K", false, 1);
        st.next_batch("K");
        assert_eq!(st.batch_done("K", false, 2), BatchNext::Escalate);
        assert!(st.take_escalation("K"));
        assert!(!st.take_escalation("K"));
        assert!(st.due(100_000_000).is_empty());
    }

    #[test]
    fn a_successful_retry_leaves_the_next_batch_its_own_retry() {
        let mut st = NodeExporterState::new(timing());
        st.begin("a", "K", PathKind::Playbook, 0);
        st.set_unhealthy("K", &ids(&["i-1", "i-2", "i-3", "i-4"]));
        st.next_batch("K");
        assert_eq!(st.batch_done("K", false, 1), BatchNext::Retry);
        st.next_batch("K");
        assert_eq!(st.batch_done("K", true, 2), BatchNext::Next);
        st.next_batch("K");
        assert_eq!(st.batch_done("K", false, 3), BatchNext::Retry);
    }

    #[test]
    fn reprobe_waits_for_alert_still_open_and_duplicates_do_not_shift_deadlines() {
        let mut st = NodeExporterState::new(timing());
        st.begin("a", "K", PathKind::Playbook, 0);
        st.set_unhealthy("K", &ids(&["i-1"]));
        st.next_batch("K");
        st.batch_done("K", true, 1_000);
        st.begin("dup", "K", PathKind::Playbook, 500_000);
        let t = 1_000 + 12 * 60_000;
        assert!(st.due(t - 1).is_empty());
        assert_eq!(st.due(t), vec![Step::ReReadAlert { key: "K".into() }]);
        assert!(st.due(t + 1).is_empty(), "no ReProbe before alert_still_open");
    }

    #[test]
    fn finish_frees_the_key_but_keeps_the_occurrence_history() {
        let mut st = NodeExporterState::new(timing());
        st.begin("a", "K", PathKind::Refresh, 0);
        st.finish("K");
        assert!(!st.is_running("K"));
        assert_eq!(st.begin("a", "K", PathKind::Refresh, 10), Begin::LeaveAlone);
    }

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

    // ---- GUI-thread helpers: tokens, regions, the instance listing, refresh status ----

    #[test]
    fn environment_allowed_is_case_insensitive_and_fails_closed() {
        let list = vec![" dev1 ".to_string(), "".to_string(), "  ".to_string()];
        assert!(environment_allowed("DEV1", &list));
        assert!(environment_allowed(" Dev1", &list));
        assert!(!environment_allowed("DEV2", &list));
        // a blank entry names nothing, and a blank environment matches nothing
        assert!(!environment_allowed("", &list));
        assert!(!environment_allowed("  ", &list));
        // empty list: nothing at all
        assert!(!environment_allowed("DEV1", &[]));
        assert!(!environment_allowed("DEV1", &["".to_string()]));
    }

    #[test]
    fn a_shell_token_is_a_plain_word() {
        for ok in ["Cassandra", "dev1", "PROD-ONE", "app_x.2"] {
            assert!(is_safe_token(ok), "{ok}");
        }
        for bad in ["", " ", "a b", "a;b", "$(id)", "`x`", "a'b", "{{x}}", "a/b", "a\nb"] {
            assert!(!is_safe_token(bad), "{bad:?}");
        }
        assert!(!is_safe_token(&"a".repeat(65)));
    }

    #[test]
    fn a_region_must_look_like_one() {
        assert!(is_safe_region("us-east-1"));
        assert!(is_safe_region("ap-southeast-2"));
        for bad in ["", "us east 1", "US-EAST-1", "us-east-1;id", "--profile", "x", "{{r}}"] {
            assert!(!is_safe_region(bad), "{bad:?}");
        }
    }

    const LISTING: &str = r#"{"Reservations":[
      {"Instances":[
        {"InstanceId":"i-0bbbbbbbbbbbbbbb2","State":{"Name":"running"},
         "Tags":[{"Key":"ApplicationName","Value":"Cassandra"},{"Key":"MMODAL_ENV","Value":"dev1"}]},
        {"InstanceId":"i-0aaaaaaaaaaaaaaa1","State":{"Name":"running"},
         "Tags":[{"Key":"ApplicationName","Value":"cassandra"},{"Key":"MMODAL_ENV","Value":"DEV1"}]}
      ]},
      {"Instances":[
        {"InstanceId":"i-0ccccccccccccccc3","State":{"Name":"running"},
         "Tags":[{"Key":"ApplicationName","Value":"Cassandra"},{"Key":"MMODAL_ENV","Value":"DEV2"}]},
        {"InstanceId":"i-0ddddddddddddddd4","State":{"Name":"stopped"},
         "Tags":[{"Key":"ApplicationName","Value":"Cassandra"},{"Key":"MMODAL_ENV","Value":"DEV1"}]},
        {"InstanceId":"i-0eeeeeeeeeeeeeee5","State":{"Name":"running"},
         "Tags":[{"Key":"ApplicationName","Value":"Cassandra-reaper"},{"Key":"MMODAL_ENV","Value":"DEV1"}]},
        {"InstanceId":"not-an-id","State":{"Name":"running"},
         "Tags":[{"Key":"ApplicationName","Value":"Cassandra"},{"Key":"MMODAL_ENV","Value":"DEV1"}]},
        {"InstanceId":"i-0aaaaaaaaaaaaaaa1","State":{"Name":"running"},
         "Tags":[{"Key":"ApplicationName","Value":"Cassandra"},{"Key":"MMODAL_ENV","Value":"DEV1"}]}
      ]}
    ]}"#;

    #[test]
    fn the_listing_keeps_running_instances_with_both_tags_case_insensitively() {
        let got = parse_tagged_instances(LISTING, " Cassandra ", "dev1").unwrap();
        // exact app match (not a substring), running only, deduped, sorted,
        // and a malformed id is dropped
        assert_eq!(got, ids(&["i-0aaaaaaaaaaaaaaa1", "i-0bbbbbbbbbbbbbbb2"]));
        assert_eq!(
            parse_tagged_instances(LISTING, "cassandra", "dev2").unwrap(),
            ids(&["i-0ccccccccccccccc3"])
        );
        assert!(parse_tagged_instances(LISTING, "kafka", "dev1").unwrap().is_empty());
    }

    #[test]
    fn an_unreadable_listing_is_an_error_not_an_empty_one() {
        assert!(parse_tagged_instances("not json", "a", "b").is_err());
        assert!(parse_tagged_instances(r#"{"Other":[]}"#, "a", "b").is_err());
        assert!(parse_tagged_instances(r#"{"Reservations":[]}"#, "a", "b").unwrap().is_empty());
        // a blank app or env names nothing rather than everything
        assert!(parse_tagged_instances(LISTING, " ", "dev1").unwrap().is_empty());
        assert!(parse_tagged_instances(LISTING, "Cassandra", "").unwrap().is_empty());
    }

    fn st(g: &str, s: Option<&str>) -> (String, Option<String>) {
        (g.to_string(), s.map(str::to_string))
    }

    #[test]
    fn refresh_overall_needs_every_group_successful() {
        assert_eq!(
            refresh_overall(&[st("g1", Some("Successful")), st("g2", Some("Successful"))]),
            RefreshOverall::Successful
        );
        assert_eq!(
            refresh_overall(&[st("g1", Some("Successful")), st("g2", Some("InProgress"))]),
            RefreshOverall::Waiting
        );
        // unreadable is waiting, never finished (the ceiling bounds it)
        assert_eq!(
            refresh_overall(&[st("g1", Some("Successful")), st("g2", None)]),
            RefreshOverall::Waiting
        );
        assert_eq!(refresh_overall(&[]), RefreshOverall::Waiting);
    }

    #[test]
    fn any_terminal_failure_fails_the_refresh_at_once() {
        for bad in ["Failed", "Cancelled", "RollbackFailed", "RollbackSuccessful"] {
            match refresh_overall(&[st("g1", Some("InProgress")), st("g2", Some(bad))]) {
                RefreshOverall::Failed(why) => {
                    assert!(why.contains("g2") && why.contains(bad), "{why}")
                }
                other => panic!("{bad}: {other:?}"),
            }
        }
    }
}
