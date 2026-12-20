//! Jira Service Management Operations (on-call) alert feed.
//!
//! Fetches the alert list from
//! `https://api.atlassian.com/jsm/ops/api/<cloud_id>/v1/alerts` and parses it
//! into [`Alert`] rows. Account / Environment / App are not top-level fields
//! on the API response — they arrive as `"Key: value"` strings inside the
//! alert's `tags` array (e.g. `"Account: 123456789012"`, `"Environment: Dev"`),
//! so [`Alert::from_raw`] splits them back out.
//!
//! Requests go through [`crate::atlassian_http`], which is also what the Jira
//! issue calls in `src/jira.rs` use — one definition of how the token reaches
//! curl (on **stdin** via `-K -`, never argv) and one place every call is
//! recorded for the Logs tab trace.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde::Deserialize;

use crate::atlassian_http;
use crate::error::{AppError, Result};

// The trace lives with the request that fills it (`src/atlassian_http.rs`),
// now that Jira issue calls land in it too. Re-exported here because the Logs
// tab has always reached it as `alerts::…` and the trace is still labelled
// **Jira Alerts** on screen — moving the path would be churn in the GUI for
// no gain.
pub use crate::atlassian_http::{clear_api_calls, recent_api_calls, ApiCall, ApiKind};

/// Alerts per request. The API caps `size` at 100.
const PAGE_SIZE: u32 = 50;

/// Stop walking the feed after this many pages, however wide the window.
const MAX_PAGES: u32 = 20;

/// Pages to walk for the open-alerts pass. Small on purpose: with
/// `query=status:open` honoured there are only ever a handful of rows, and
/// this pass runs on every refresh of the Alerts window.
const OPEN_MAX_PAGES: u32 = 4;

/// Credentials + site for the alerts API. Resolved environment → Windows
/// Credential Manager (see `jsm_auth::load_auth`) — never from
/// `assets/features.json`, which is committed and must never carry any of
/// these values.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AlertsAuth {
    pub email: String,
    pub token: String,
    pub cloud_id: String,
}

impl AlertsAuth {
    /// True when every field needed to make a request is present.
    pub fn is_complete(&self) -> bool {
        !self.email.trim().is_empty()
            && !self.token.trim().is_empty()
            && !self.cloud_id.trim().is_empty()
    }
}

/// One alert row, flattened for display.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Alert {
    pub id: String,
    pub tiny_id: String,
    /// `createdAt` exactly as the API returned it (RFC 3339, UTC).
    pub created_at: String,
    pub priority: String,
    pub status: String,
    pub acknowledged: bool,
    pub message: String,
    pub source: String,
    pub count: u64,
    /// From the `Account: …` tag. Empty when the alert carries no such tag.
    pub account: String,
    /// From the `Environment: …` tag.
    pub environment: String,
    /// From the `App: …` tag.
    pub app: String,
    pub tags: Vec<String>,
    /// Free-text body. Absent from the list view on some integrations, so
    /// never assume it is populated.
    pub description: String,
    /// `extraProperties`, string values only. Non-string values are dropped
    /// rather than failing the alert.
    ///
    /// Note the feed sometimes carries a literal `{{extraProperties}}` key —
    /// an unrendered template holding a flattened copy of this same map. It
    /// is kept here verbatim but must never be matched against: it duplicates
    /// values that also appear properly, and it disappears the day the
    /// template is fixed.
    pub extra: BTreeMap<String, String>,
    /// Who the alert is assigned to, as the API names them (an email, a
    /// username or an account id depending on the tenant). Empty when
    /// unassigned.
    pub owner: String,
    /// Every identifier the `owner` field carried (the string itself, or an
    /// object's `accountId` / `id` / `username` / `email`), for matching.
    pub owner_ids: Vec<String>,
    /// The `owner` field exactly as the API sent it (compact JSON), and the
    /// alert's top-level field names. Diagnostic only: they say what shape
    /// this tenant uses for assignment.
    pub owner_raw: String,
    pub field_keys: String,
}

/// Raw shape of a single alert in the API response. Unknown fields ignored;
/// missing ones fall back to `Default` (the feed omits empty tags entirely).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawAlert {
    id: String,
    #[serde(rename = "tinyId")]
    tiny_id: String,
    #[serde(rename = "createdAt")]
    created_at: String,
    priority: String,
    status: String,
    acknowledged: bool,
    message: String,
    source: String,
    count: u64,
    tags: Vec<String>,
    description: String,
    #[serde(rename = "extraProperties")]
    extra_properties: serde_json::Map<String, serde_json::Value>,
    owner: serde_json::Value,
}

/// The alert list envelope. The API has used both `values` and `data` for the
/// page body across versions, so accept either.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct AlertsPage {
    values: Vec<RawAlert>,
    data: Vec<RawAlert>,
    links: Links,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Links {
    next: Option<String>,
}

/// Reads the `owner` field, which is a plain string on some tenants and an
/// object on others. Returns the text to show and every identifier in it.
fn owner_parts(v: &serde_json::Value) -> (String, Vec<String>) {
    match v {
        serde_json::Value::String(s) => {
            let s = s.trim().to_string();
            if s.is_empty() { (String::new(), vec![]) } else { (s.clone(), vec![s]) }
        }
        serde_json::Value::Object(o) => {
            let ids: Vec<String> = ["accountId", "id", "username", "email", "name"]
                .iter()
                .filter_map(|k| o.get(*k).and_then(|x| x.as_str()))
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect();
            let shown = ["name", "username", "email", "accountId", "id"]
                .iter()
                .find_map(|k| o.get(*k).and_then(|x| x.as_str()).filter(|x| !x.trim().is_empty()))
                .unwrap_or("")
                .to_string();
            (shown, ids)
        }
        _ => (String::new(), vec![]),
    }
}

/// Pull the value out of a `"Key: value"` tag, case-insensitively on the key.
/// Returns `None` when the tag has no colon or a different key.
fn tag_value(tag: &str, key: &str) -> Option<String> {
    let (k, v) = tag.split_once(':')?;
    if k.trim().eq_ignore_ascii_case(key) {
        Some(v.trim().to_string())
    } else {
        None
    }
}

/// First value for `key` across all of `tags`, or empty when absent.
fn first_tag_value(tags: &[String], key: &str) -> String {
    tags.iter()
        .find_map(|t| tag_value(t, key))
        .unwrap_or_default()
}

impl Alert {
    fn from_raw(raw: RawAlert) -> Self {
        let account = first_tag_value(&raw.tags, "Account");
        let environment = first_tag_value(&raw.tags, "Environment");
        let app = first_tag_value(&raw.tags, "App");
        let extra = raw
            .extra_properties
            .into_iter()
            .filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string())))
            .collect::<BTreeMap<_, _>>();
        let (owner, owner_ids) = owner_parts(&raw.owner);
        Self {
            id: raw.id,
            tiny_id: raw.tiny_id,
            created_at: raw.created_at,
            priority: raw.priority,
            status: raw.status,
            acknowledged: raw.acknowledged,
            message: raw.message,
            source: raw.source,
            count: raw.count,
            account,
            environment,
            app,
            tags: raw.tags,
            description: raw.description,
            extra,
            owner,
            owner_ids,
            owner_raw: raw.owner.to_string(),
            field_keys: String::new(),
        }
    }

    /// True when the alert is assigned to any of `mine` (compared without
    /// regard to case; blanks never match). The API has not been seen to say
    /// which spelling it uses, so the caller passes every spelling it knows:
    /// the Atlassian account id and the login email.
    pub fn is_assigned_to(&self, mine: &[&str]) -> bool {
        self.owner_ids.iter().any(|o| {
            let o = o.trim();
            !o.is_empty() && mine.iter().any(|m| !m.trim().is_empty() && m.trim().eq_ignore_ascii_case(o))
        })
    }

    /// `createdAt` parsed to a UTC timestamp. `None` when the API sent
    /// something that isn't RFC 3339.
    pub fn created_utc(&self) -> Option<DateTime<Utc>> {
        DateTime::parse_from_rfc3339(&self.created_at)
            .ok()
            .map(|dt| dt.with_timezone(&Utc))
    }
}

/// Parse one page of alert JSON into rows.
pub fn parse_alerts_page(body: &str) -> Result<(Vec<Alert>, Option<String>)> {
    let page: AlertsPage = serde_json::from_str(body).map_err(|e| {
        AppError::Parse(format!("alerts: could not parse API response: {e}"))
    })?;
    let raws = if page.values.is_empty() {
        page.data
    } else {
        page.values
    };
    let alerts = raws.into_iter().map(Alert::from_raw).collect();
    Ok((alerts, page.links.next))
}

/// Pull the `offset` query parameter out of the `links.next` URL.
fn offset_from_next(next: &str) -> Option<u32> {
    let query = next.split_once('?')?.1;
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        if k == "offset" {
            v.parse().ok()
        } else {
            None
        }
    })
}

/// Fetch every alert created within the last `window_min` minutes, newest
/// first. Walks the feed page by page and stops as soon as a page runs past
/// the cutoff (the feed is sorted `createdAt desc`, so everything after that
/// is older too).
/// Whether this alert belongs in the window's results.
///
/// **The window governs closed alerts only.** An open alert is shown however
/// old it is: one acknowledged two hours ago and never closed is the single
/// most important row on the screen, and it used to disappear the moment it
/// aged past the selected window — found by having to widen the window to
/// 4 hours to see a live incident.
///
/// `acknowledged` is *not* closed. It is a separate field, and acking is what
/// you do to an alert you are working; only `status` says whether it is over.
///
/// An unparseable timestamp is kept whatever its status — better a visible
/// odd row than a silently missing alert, which is the rule this already had.
fn retain_in_window(alert: &Alert, cutoff: chrono::DateTime<Utc>) -> bool {
    if !alert.status.trim().eq_ignore_ascii_case("closed") {
        return true;
    }
    alert.created_utc().map(|t| t >= cutoff).unwrap_or(true)
}

/// Whether a page's oldest row predates the cutoff, i.e. the walk can stop.
///
/// `None` — nothing on the page carried a parseable timestamp — keeps
/// walking: it says nothing about the cutoff, and stopping there would end
/// the whole fetch on one malformed page.
fn page_is_past_cutoff(
    oldest: Option<chrono::DateTime<Utc>>,
    cutoff: chrono::DateTime<Utc>,
) -> bool {
    oldest.map(|t| t < cutoff).unwrap_or(false)
}

/// Every alert that is still open, whatever its age.
///
/// A separate pass rather than walking the whole feed until the oldest open
/// alert is found: that walk has no bound — one forgotten open alert would
/// drag it to `MAX_PAGES` on every 10-second refresh — while this one asks
/// the API for exactly the rows wanted.
///
/// **Defensive about the `query` parameter.** If the API ignores it, this
/// degrades to "the open alerts among the newest few pages" rather than
/// returning closed rows: the result is filtered by status here as well,
/// so a server that does not honour the filter costs coverage, never
/// correctness. `OPEN_MAX_PAGES` is small for the same reason — with the
/// filter working there is nothing to page through.
/// Whether an alert is still live.
///
/// **`closed` is the only status that ends one.** `acked` is a real third
/// value on this tenant, and an acknowledged alert is precisely one somebody
/// is *working* — so anything phrased as "not open" would drop it from the
/// toolbar count exactly while it matters most. The same distinction
/// [`crate::reaper::alert_is_closed`] turns on, and the same one that makes
/// `fetch_recent`'s window govern closed alerts only.
pub fn is_open(a: &Alert) -> bool {
    !a.status.trim().eq_ignore_ascii_case("closed")
}

/// How many of these alerts are still open — the number on the **Alerts**
/// button.
///
/// Taken over whatever rows the caller holds rather than over a fetch of its
/// own, so the open Alerts window and the background poll count the same way.
/// The window's rows deliberately carry closed history (that is what its
/// lookback is for), and counting those would make a settled night read as a
/// busy one.
pub fn open_count(alerts: &[Alert]) -> usize {
    alerts.iter().filter(|a| is_open(a)).count()
}

/// Every open alert, whatever its age — the toolbar badge's own fetch.
///
/// [`fetch_recent`]'s bounded `status:open` pass on its own, rather than
/// `fetch_recent` itself: the badge wants one number, and that walks up to
/// `MAX_PAGES` of closed history the count has no use for. Polled on a timer
/// while the Alerts window is **shut**, so a page that arrived before anyone
/// looked is still on the button.
pub fn fetch_open_alerts(auth: &AlertsAuth) -> Result<Vec<Alert>> {
    if !auth.is_complete() {
        return Err(AppError::InvalidArgument(
            "alerts: email, token and cloud id must all be set (see assets/features.json)"
                .to_string(),
        ));
    }
    let base = format!(
        "https://api.atlassian.com/jsm/ops/api/{}/v1/alerts",
        auth.cloud_id.trim()
    );
    fetch_open(auth, &base)
}

fn fetch_open(auth: &AlertsAuth, base: &str) -> Result<Vec<Alert>> {
    let mut out: Vec<Alert> = Vec::new();
    let mut offset: u32 = 0;
    for _ in 0..OPEN_MAX_PAGES {
        let body = curl_request(
            auth,
            base,
            &[
                ("query", "status:open".to_string()),
                ("sort", "createdAt".to_string()),
                ("order", "desc".to_string()),
                ("size", PAGE_SIZE.to_string()),
                ("offset", offset.to_string()),
            ],
            None,
        )?;
        let (alerts, next) = parse_alerts_page(&body)?;
        if alerts.is_empty() {
            break;
        }
        out.extend(alerts.into_iter().filter(is_open));
        let Some(next) = next else { break };
        let Some(next_offset) = offset_from_next(&next) else {
            break;
        };
        if next_offset <= offset {
            break; // defensive: never loop on a non-advancing cursor
        }
        offset = next_offset;
    }
    Ok(out)
}

/// How many pages `fetch_recent` may walk. A day or less keeps the usual cap:
/// the refresh runs every 10 seconds. A longer lookback is a deliberate search
/// of old alerts, so it may go much deeper (the walk still stops at the first
/// page past the cutoff).
pub fn max_pages_for(window_min: i64) -> u32 {
    if window_min > 1440 {
        MAX_PAGES * 10
    } else {
        MAX_PAGES
    }
}

pub fn fetch_recent(auth: &AlertsAuth, window_min: i64) -> Result<Vec<Alert>> {
    if !auth.is_complete() {
        return Err(AppError::InvalidArgument(
            "alerts: email, token and cloud id must all be set (see assets/features.json)"
                .to_string(),
        ));
    }
    let cutoff = Utc::now() - Duration::minutes(window_min.max(1));
    let base = format!(
        "https://api.atlassian.com/jsm/ops/api/{}/v1/alerts",
        auth.cloud_id.trim()
    );

    let mut out: Vec<Alert> = Vec::new();
    let mut offset: u32 = 0;
    for _ in 0..max_pages_for(window_min) {
        let body = curl_get(auth, &base, offset)?;
        let (alerts, next) = parse_alerts_page(&body)?;
        if alerts.is_empty() {
            break;
        }
        // A row with an unparseable timestamp is kept rather than dropped —
        // better a visible odd row than a silently missing alert.
        let oldest_in_page = alerts.last().and_then(|a| a.created_utc());
        out.extend(alerts.into_iter().filter(|a| retain_in_window(a, cutoff)));
        if page_is_past_cutoff(oldest_in_page, cutoff) {
            break;
        }
        let Some(next) = next else { break };
        let Some(next_offset) = offset_from_next(&next) else {
            break;
        };
        if next_offset <= offset {
            break; // defensive: never loop on a non-advancing cursor
        }
        offset = next_offset;
    }

    // Open alerts, whatever their age. Merged rather than replacing the walk
    // above: that one carries the closed history the window is actually for.
    //
    // A failure here is logged by the caller through the usual error path
    // only if *everything* failed — an open-pass failure alone degrades to
    // the windowed results, which is what this returned before open alerts
    // were pinned. Losing the window as well because one extra request
    // failed would be the worse trade.
    match fetch_open(auth, &base) {
        Ok(open) => {
            for a in open {
                if !out.iter().any(|seen| seen.id == a.id) {
                    out.push(a);
                }
            }
        }
        Err(e) => {
            eprintln!("alerts: open-alert pass failed, showing the window only: {e}");
        }
    }

    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(out)
}

/// Reject anything that would escape the URL path when interpolated. Accepts
/// ASCII alphanumerics plus `-`/`_`, up to 128 characters — permissive enough
/// to also cover a schedule id, while still refusing `/`, `.`, `%`,
/// whitespace, empty, and over-long values. The acknowledge POST is a
/// mutation, so this is the one validation guarding it.
fn validate_alert_id(alert_id: &str) -> Result<()> {
    let ok = !alert_id.is_empty()
        && alert_id.len() <= 128
        && alert_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok {
        Ok(())
    } else {
        Err(AppError::InvalidArgument(format!(
            "alerts: refusing malformed alert id ({} chars)",
            alert_id.len()
        )))
    }
}

/// Every URL an alert carries, in the order found, deduplicated.
///
/// These alerts are machine-generated and the useful link — a Grafana panel,
/// a runbook, a dashboard — arrives buried in the description or in an
/// `extraProperties` value rather than in a field of its own. Scanning is the
/// only way to surface them.
///
/// **The `{{extraProperties}}` key is skipped**, as everywhere else here: the
/// feed sometimes serves that unrendered template holding a flattened copy of
/// the same map, so matching it would list every link twice.
pub fn extract_links(alert: &Alert) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let push_from = |text: &str, out: &mut Vec<String>| {
        for url in find_urls(text) {
            if !out.contains(&url) {
                out.push(url);
            }
        }
    };
    push_from(&alert.message, &mut out);
    push_from(&alert.description, &mut out);
    for (key, value) in &alert.extra {
        if key.contains("{{") {
            continue;
        }
        push_from(value, &mut out);
    }
    for tag in &alert.tags {
        push_from(tag, &mut out);
    }
    out
}

/// URLs inside one string.
///
/// Trailing punctuation is trimmed because these appear in prose — a link at
/// the end of a sentence, or wrapped in brackets — and a URL carrying a
/// trailing `.` or `)` is broken in a way that is invisible until someone
/// pastes it.
fn find_urls(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("http://").or_else(|| rest.find("https://")) {
        let tail = &rest[start..];
        let end = tail
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == '<' || c == '>')
            .unwrap_or(tail.len());
        let url = tail[..end].trim_end_matches(|c| ",.;:!)]}".contains(c));
        if url.len() > "https://".len() {
            out.push(url.to_string());
        }
        rest = &tail[end..];
    }
    out
}

/// One request against the alerts API, with this site's credentials.
///
/// A thin wrapper over [`atlassian_http::request`]: the credentials-on-stdin
/// handling and the Logs-tab trace live there, shared with the Jira issue
/// calls in `src/jira.rs`, so there is exactly one definition of how a token
/// reaches curl.
fn curl_request(
    auth: &AlertsAuth,
    url: &str,
    query: &[(&str, String)],
    post_body: Option<&str>,
) -> Result<String> {
    atlassian_http::request(
        &auth.email,
        &auth.token,
        atlassian_http::ApiKind::Alerts,
        url,
        query,
        post_body,
    )
}

/// Base `…/v1` for this site.
fn ops_base(auth: &AlertsAuth) -> String {
    format!("https://api.atlassian.com/jsm/ops/api/{}/v1", auth.cloud_id.trim())
}

fn require_complete(auth: &AlertsAuth) -> Result<()> {
    if auth.is_complete() {
        Ok(())
    } else {
        Err(AppError::InvalidArgument(
            "alerts: email, token and cloud id must all be set".to_string(),
        ))
    }
}

/// Parse a single-alert response. The API returns the alert either bare or
/// wrapped in `{"data": …}` / `{"value": …}` depending on the endpoint.
pub fn parse_single_alert(body: &str) -> Result<Alert> {
    let v: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| AppError::Parse(format!("alerts: could not parse alert: {e}")))?;
    let inner = v.get("data").or_else(|| v.get("value")).unwrap_or(&v);
    let raw: RawAlert = serde_json::from_value(inner.clone())
        .map_err(|e| AppError::Parse(format!("alerts: unexpected alert shape: {e}")))?;
    let mut alert = Alert::from_raw(raw);
    if let Some(o) = inner.as_object() {
        alert.field_keys = o.keys().cloned().collect::<Vec<_>>().join(",");
    }
    Ok(alert)
}

/// The newest `count` alerts, newest first. One request, no paging — the
/// remediation poller wants a fixed-size window of recent alerts, not a
/// time-bounded walk.
pub fn fetch_latest(auth: &AlertsAuth, count: u32) -> Result<Vec<Alert>> {
    require_complete(auth)?;
    let url = format!("{}/alerts", ops_base(auth));
    let body = curl_request(
        auth,
        &url,
        &[
            ("sort", "createdAt".to_string()),
            ("order", "desc".to_string()),
            ("size", count.clamp(1, 100).to_string()),
        ],
        None,
    )?;
    let (alerts, _next) = parse_alerts_page(&body)?;
    Ok(alerts)
}

/// One alert by id. Used for the last-look abort and the stage-2 closure
/// watch, so its failure must stay distinguishable from "not closed".
pub fn fetch_alert(auth: &AlertsAuth, alert_id: &str) -> Result<Alert> {
    require_complete(auth)?;
    validate_alert_id(alert_id)?;
    let url = format!("{}/alerts/{alert_id}", ops_base(auth));
    let body = curl_request(auth, &url, &[], None)?;
    parse_single_alert(&body)
}

/// Acknowledge an alert. Only ever called on the on-call path: acking off
/// call would suppress the real on-call engineer's escalation.
pub fn acknowledge_alert(auth: &AlertsAuth, alert_id: &str) -> Result<()> {
    require_complete(auth)?;
    validate_alert_id(alert_id)?;
    let url = format!("{}/alerts/{alert_id}/acknowledge", ops_base(auth));
    curl_request(auth, &url, &[], Some("{}"))?;
    Ok(())
}

/// The JSON bodies to try for an assignment. Atlassian's published spec
/// (`AssignAlertRequest`, required `accountId`) is a FLAT object:
/// `{"accountId":"<id>"}`. Nesting it under `owner` -- the Opsgenie shape --
/// is what produced 422 `: must not be blank`. The nested spellings stay as
/// fallbacks only. Built with `serde_json` so nothing in a value can break
/// out of the body.
pub fn assign_bodies(account_id: &str, _email: &str) -> Vec<String> {
    vec![
        serde_json::json!({ "accountId": account_id }),
        serde_json::json!({ "owner": { "accountId": account_id } }),
    ]
    .into_iter()
    .map(|b| b.to_string())
    .collect()
}

/// The first body in [`assign_bodies`].
pub fn assign_body(account_id: &str) -> String {
    assign_bodies(account_id, "").remove(0)
}

/// Assign an alert to an Atlassian account (`POST .../alerts/{id}/assign`).
///
/// A rejected body (422/400) moves on to the next spelling; the first accepted
/// one wins. If all are refused the last error is returned.
pub fn assign_alert(auth: &AlertsAuth, alert_id: &str, account_id: &str) -> Result<()> {
    assign_alert_traced(auth, alert_id, account_id).1
}

/// The shape of a body for the log: its keys, never the values (the account id
/// and login are not for a log that gets pasted into tickets).
fn body_shape(body: &str) -> String {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return "?".to_string();
    };
    let Some(top) = v.as_object() else {
        return "?".to_string();
    };
    let parts: Vec<String> = top
        .iter()
        .map(|(k, val)| match val.as_object() {
            Some(o) => {
                let keys: Vec<&str> = o.keys().map(String::as_str).collect();
                format!("{k}{{{}}}", keys.join(","))
            }
            None => k.clone(),
        })
        .collect();
    parts.join("+")
}

/// [`assign_alert`] plus one line per body tried, so a failure shows which
/// spellings the API refused and what it said.
pub fn assign_alert_traced(
    auth: &AlertsAuth,
    alert_id: &str,
    account_id: &str,
) -> (Vec<String>, Result<()>) {
    let mut lines: Vec<String> = Vec::new();
    if let Err(e) = require_complete(auth).and_then(|_| validate_alert_id(alert_id)) {
        return (lines, Err(e));
    }
    if account_id.trim().is_empty() {
        return (
            lines,
            Err(AppError::Parse(
                "alerts: no Atlassian account id to assign to (set MY_ID or store it in Credential Manager)"
                    .to_string(),
            )),
        );
    }
    let url = format!("{}/alerts/{alert_id}/assign", ops_base(auth));
    let bodies = assign_bodies(account_id.trim(), &auth.email);
    let total = bodies.len();
    let mut last = None;
    for (i, body) in bodies.iter().enumerate() {
        let shape = body_shape(body);
        match curl_request(auth, &url, &[], Some(body)) {
            Ok(_) => {
                lines.push(format!("assign try {}/{total} {shape}: accepted", i + 1));
                return (lines, Ok(()));
            }
            Err(e) => {
                let text = e.to_string();
                let rejected = text.contains("422") || text.contains("400");
                lines.push(format!(
                    "assign try {}/{total} {shape}: {}: {text}",
                    i + 1,
                    if rejected { "refused" } else { "failed, not trying more" }
                ));
                last = Some(e);
                if !rejected {
                    break;
                }
            }
        }
    }
    let err = last.unwrap_or_else(|| AppError::Parse("alerts: assign: no body to send".to_string()));
    (lines, Err(err))
}

/// What [`assign_if_open`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignOutcome {
    Assigned,
    /// The alert had closed, so nothing was assigned.
    AlreadyClosed,
}

/// The escalation: re-read the alert and assign it to `account_id` only if it
/// is still open. A closed alert is left alone, and a failed re-read is an
/// error rather than a guess either way.
pub fn assign_if_open(auth: &AlertsAuth, alert_id: &str, account_id: &str) -> Result<AssignOutcome> {
    let alert = fetch_alert(auth, alert_id)?;
    if !is_open(&alert) {
        return Ok(AssignOutcome::AlreadyClosed);
    }
    assign_alert(auth, alert_id, account_id)?;
    Ok(AssignOutcome::Assigned)
}

/// The JSON body for a note: `{"note": "<text>"}`, built with `serde_json`
/// so quotes, backslashes and newlines in arbitrary text cannot break out.
pub fn note_body(note: &str) -> String {
    serde_json::json!({ "note": note }).to_string()
}

/// Add a note to an alert (`POST .../alerts/{id}/notes`).
///
/// The endpoint and body are assumed from the Opsgenie-compatible API and
/// must be verified against the live tenant on first real use. A non-2xx
/// surfaces as an error via `curl_request`'s `--fail-with-body`.
pub fn add_note(auth: &AlertsAuth, alert_id: &str, note: &str) -> Result<()> {
    require_complete(auth)?;
    validate_alert_id(alert_id)?;
    let url = format!("{}/alerts/{alert_id}/notes", ops_base(auth));
    curl_request(auth, &url, &[], Some(&note_body(note)))?;
    Ok(())
}

/// Close an alert (`POST .../alerts/{id}/close`).
///
/// The endpoint is ASSUMED from the Opsgenie-compatible API and must be
/// verified against the live tenant on first real use. A non-2xx surfaces
/// as an error via `curl_request`'s `--fail-with-body`.
pub fn close_alert(auth: &AlertsAuth, alert_id: &str) -> Result<()> {
    require_complete(auth)?;
    validate_alert_id(alert_id)?;
    let url = format!("{}/alerts/{alert_id}/close", ops_base(auth));
    curl_request(auth, &url, &[], Some("{}"))?;
    Ok(())
}

/// One note on an alert.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AlertNote {
    pub note: String,
    pub owner: String,
    /// As the API returned it (RFC 3339, UTC).
    pub created_at: String,
}

/// Reads a notes reply: `{"data":[{"note":..,"owner":..,"createdAt":..}]}`
/// (a bare array is accepted too). A reply with neither is an error -- "no
/// notes" and "could not read them" must not look alike.
pub fn parse_notes(body: &str) -> Result<Vec<AlertNote>> {
    let v: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| AppError::Parse(format!("alerts: unreadable notes reply: {e}")))?;
    // This API wraps lists in `values` (as the alert feed does); the
    // Opsgenie-compatible spelling is `data`.
    let list = ["values", "data", "value", "notes", "items"]
        .iter()
        .find_map(|k| v.get(*k).and_then(|d| d.as_array()))
        .or_else(|| v.as_array())
        .ok_or_else(|| {
            let keys: Vec<&str> = v
                .as_object()
                .map(|o| o.keys().map(String::as_str).collect())
                .unwrap_or_default();
            AppError::Parse(format!("alerts: the notes reply has no list (keys: {keys:?})"))
        })?;
    let text = |n: &serde_json::Value, keys: &[&str]| -> String {
        keys.iter()
            .find_map(|k| n.get(*k).and_then(|x| x.as_str()))
            .unwrap_or("")
            .to_string()
    };
    Ok(list
        .iter()
        .map(|n| AlertNote {
            note: text(n, &["note", "text", "message"]),
            owner: text(n, &["owner", "user", "createdBy"]),
            created_at: text(n, &["createdAt", "created_at", "createdDate"]),
        })
        .collect())
}

/// Read an alert's notes (`GET .../alerts/{id}/notes`).
///
/// The endpoint is assumed from the Opsgenie-compatible API, like
/// `add_note`'s, and is unverified against the live tenant.
pub fn fetch_notes(auth: &AlertsAuth, alert_id: &str) -> Result<Vec<AlertNote>> {
    require_complete(auth)?;
    validate_alert_id(alert_id)?;
    let url = format!("{}/alerts/{alert_id}/notes", ops_base(auth));
    let body = curl_request(auth, &url, &[], None)?;
    parse_notes(&body)
}

/// Raw body of the schedule's current on-call response. Returned unparsed:
/// `oncall::response_mentions` scans it, since the shape is not stable.
pub fn fetch_on_calls(auth: &AlertsAuth, schedule_id: &str) -> Result<String> {
    require_complete(auth)?;
    // Same character rules — it is interpolated into a URL path, and relaxing
    // this would widen the validation that also guards the acknowledge POST.
    // Consequence: `schedule_id` must be the id, not a friendly schedule name
    // (names may contain spaces). The error names the field, so this is
    // self-explanatory when someone configures a name by mistake.
    validate_alert_id(schedule_id)?;
    let url = format!("{}/schedules/{schedule_id}/on-calls", ops_base(auth));
    curl_request(auth, &url, &[("flat", "true".to_string())], None)
}

/// Raw body of the schedule timeline for the next `months` months: every
/// rotation's periods with start/end dates. Unparsed, like [`fetch_on_calls`]
/// — `oncall::parse_shifts` walks it, since the nesting has varied.
pub fn fetch_timeline(auth: &AlertsAuth, schedule_id: &str, months: u32) -> Result<String> {
    require_complete(auth)?;
    validate_alert_id(schedule_id)?;
    let url = format!("{}/schedules/{schedule_id}/timeline", ops_base(auth));
    curl_request(
        auth,
        &url,
        &[
            ("interval", months.max(1).to_string()),
            ("intervalUnit", "months".to_string()),
        ],
        None,
    )
}

/// One GET against the alerts endpoint. Credentials go in on stdin via curl's
/// `-K -` config so the token never appears in argv.
fn curl_get(auth: &AlertsAuth, base: &str, offset: u32) -> Result<String> {
    curl_request(
        auth,
        base,
        &[
            ("sort", "createdAt".to_string()),
            ("order", "desc".to_string()),
            ("size", PAGE_SIZE.to_string()),
            ("offset", offset.to_string()),
        ],
        None,
    )
}

/// The cutoff timestamp `window_min` ago, in the same RFC 3339 form the API
/// uses. Exposed for logging/diagnostics.
pub fn cutoff_string(window_min: i64) -> String {
    (Utc::now() - Duration::minutes(window_min.max(1)))
        .to_rfc3339_opts(SecondsFormat::Millis, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The note text will be multi-line `df -h` output; quotes, backslashes,
    /// newlines and non-ASCII must all survive the trip through JSON.
    #[test]
    fn a_note_body_cannot_break_out_of_its_json() {
        let text = "Filesystem \"root\"\n/dev/xvda1 80% C:\\path \u{00e9}\u{2714}\r\n\ttab";
        let body = note_body(text);
        let v: serde_json::Value = serde_json::from_str(&body).expect("valid json");
        assert_eq!(v["note"].as_str(), Some(text));
    }

    #[test]
    fn the_note_body_has_one_field_named_note() {
        let v: serde_json::Value = serde_json::from_str(&note_body("hi")).unwrap();
        let obj = v.as_object().unwrap();
        assert_eq!(obj.len(), 1);
        assert_eq!(obj["note"], "hi");
    }

    fn row(status: &str) -> Alert {
        Alert { status: status.to_string(), ..Default::default() }
    }

    /// The badge counts alerts that are still live, and an **acknowledged**
    /// alert is one somebody is working — it stays counted. Only `closed`
    /// takes a row off the button.
    #[test]
    fn the_assign_body_names_the_account_id() {
        assert_eq!(assign_body("abc:123"), r#"{"accountId":"abc:123"}"#);
    }

    #[test]
    fn owner_is_read_from_a_string_or_an_object() {
        let (shown, ids) = owner_parts(&serde_json::json!("me@x.com"));
        assert_eq!((shown.as_str(), ids.len()), ("me@x.com", 1));
        let (shown, ids) = owner_parts(&serde_json::json!({"accountId":"abc","email":"me@x.com"}));
        assert_eq!(shown, "me@x.com");
        assert_eq!(ids, vec!["abc", "me@x.com"]);
        assert_eq!(owner_parts(&serde_json::json!("")).0, "");
        assert_eq!(owner_parts(&serde_json::Value::Null).1.len(), 0);
    }

    #[test]
    fn assignment_matches_any_known_spelling_and_never_a_blank() {
        let a = Alert { owner_ids: vec!["Me@X.com".to_string()], ..Default::default() };
        assert!(a.is_assigned_to(&["abc", "me@x.com"]));
        assert!(!a.is_assigned_to(&["abc", ""]));
        assert!(!Alert::default().is_assigned_to(&["", "abc"]));
    }

    #[test]
    fn the_open_count_keeps_acknowledged_alerts_and_drops_closed_ones() {
        let rows = vec![
            row("open"),
            row("acked"),
            // Case and padding both drift on this feed.
            row("CLOSED"),
            row(" closed "),
            // A status the API has never sent is not evidence the alert is
            // over, so it counts.
            row("snoozed"),
        ];
        assert_eq!(open_count(&rows), 3);
        assert!(is_open(&row("acked")));
        assert!(!is_open(&row("Closed")));
        assert_eq!(open_count(&[]), 0);
    }

    /// The badge's fetch refuses to build a request against nowhere, rather
    /// than shelling out to be told no.
    #[test]
    fn the_open_alert_fetch_refuses_incomplete_credentials() {
        let auth = AlertsAuth {
            email: "me@example.com".to_string(),
            token: String::new(),
            cloud_id: "cloud".to_string(),
        };
        assert!(fetch_open_alerts(&auth).is_err());
    }

    #[test]
    fn links_are_found_wherever_the_feed_buried_them() {
        let mut alert = Alert {
            message: "Gateway down, see https://grafana.example.com/d/abc".to_string(),
            description: "Runbook: https://wiki.example.com/runbook#step-2.\n\
                          Dashboard (https://grafana.example.com/d/xyz)".to_string(),
            ..Default::default()
        };
        alert.extra.insert("url".to_string(), "https://example.com/panel".to_string());
        alert.tags.push("Doc: http://intranet.example.com/doc".to_string());

        let links = extract_links(&alert);
        assert_eq!(
            links,
            vec![
                "https://grafana.example.com/d/abc",
                // A trailing sentence full stop is trimmed -- a URL carrying
                // one is broken in a way nobody notices until they paste it.
                "https://wiki.example.com/runbook#step-2",
                // ...and so is a wrapping bracket.
                "https://grafana.example.com/d/xyz",
                "https://example.com/panel",
                "http://intranet.example.com/doc",
            ]
        );
    }

    #[test]
    fn the_unrendered_template_key_is_not_scanned_for_links() {
        // The feed sometimes serves `{{extraProperties}}` holding a flattened
        // copy of the same map; scanning it lists every link twice.
        let mut alert = Alert::default();
        alert.extra.insert("url".to_string(), "https://example.com/a".to_string());
        alert
            .extra
            .insert("{{extraProperties}}".to_string(), "url=https://example.com/a".to_string());
        assert_eq!(extract_links(&alert), vec!["https://example.com/a"]);
    }

    #[test]
    fn an_alert_with_no_links_yields_none() {
        let alert = Alert {
            message: "no links here".to_string(),
            description: "still none".to_string(),
            ..Default::default()
        };
        assert!(extract_links(&alert).is_empty());
        // A bare scheme is not a link.
        let bare = Alert { message: "https://".to_string(), ..Default::default() };
        assert!(extract_links(&bare).is_empty());
    }

    /// Trimmed-down copy of a real response (the shape in the screenshot).
    const SAMPLE: &str = r#"{
      "values": [{
        "id": "aaaa-1111",
        "tinyId": "9945",
        "createdAt": "2026-07-13T15:21:12.874Z",
        "updatedAt": "2026-07-13T15:37:42.921Z",
        "message": "[Catalyst Gateway]: Gateway-Global-Request-Time-(seconds)-Warning",
        "entity": "",
        "source": "Grafana",
        "status": "open",
        "alias": "some-alias-63",
        "tags": [
          "Account: 123456789012",
          "App: Catalyst Gateway",
          "Environment: Dev",
          "Metric: Global-Request-Time-(seconds)",
          "Resource Type: Catalyst Gateway"
        ],
        "acknowledged": false,
        "count": 4,
        "owner": "",
        "snoozed": false,
        "priority": "P4"
      }],
      "links": {"next": "/v1/alerts?offset=1&size=1&sort=createdAt&order=desc"},
      "count": 31240
    }"#;

    #[test]
    fn parses_account_and_environment_from_tags() {
        let (alerts, next) = parse_alerts_page(SAMPLE).expect("parses");
        assert_eq!(alerts.len(), 1);
        let a = &alerts[0];
        assert_eq!(a.account, "123456789012");
        assert_eq!(a.environment, "Dev");
        assert_eq!(a.app, "Catalyst Gateway");
        assert_eq!(a.tiny_id, "9945");
        assert_eq!(a.priority, "P4");
        assert_eq!(a.status, "open");
        assert!(!a.acknowledged);
        assert_eq!(a.count, 4);
        assert_eq!(next.as_deref(), Some("/v1/alerts?offset=1&size=1&sort=createdAt&order=desc"));
    }

    #[test]
    fn tag_keys_are_case_insensitive_and_space_tolerant() {
        let tags = vec![
            "account:  42 ".to_string(),
            "ENVIRONMENT:Prod".to_string(),
        ];
        assert_eq!(first_tag_value(&tags, "Account"), "42");
        assert_eq!(first_tag_value(&tags, "Environment"), "Prod");
    }

    #[test]
    fn missing_tags_yield_empty_fields() {
        let body = r#"{"values":[{"id":"x","tinyId":"1","createdAt":"2026-07-13T15:21:12.874Z"}]}"#;
        let (alerts, next) = parse_alerts_page(body).expect("parses");
        assert_eq!(alerts[0].account, "");
        assert_eq!(alerts[0].environment, "");
        assert!(next.is_none());
    }

    #[test]
    fn a_metric_tag_is_not_mistaken_for_account() {
        // "Resource Type: …" also contains a colon; only exact key matches win.
        let tags = vec!["Resource Type: Catalyst Gateway".to_string()];
        assert_eq!(first_tag_value(&tags, "Account"), "");
    }

    #[test]
    fn data_key_is_accepted_as_well_as_values() {
        let body = r#"{"data":[{"id":"x","tinyId":"7","tags":["Account: 9"]}]}"#;
        let (alerts, _) = parse_alerts_page(body).expect("parses");
        assert_eq!(alerts[0].tiny_id, "7");
        assert_eq!(alerts[0].account, "9");
    }

    #[test]
    fn next_offset_is_extracted() {
        assert_eq!(
            offset_from_next("/v1/alerts?offset=50&size=50&sort=createdAt"),
            Some(50)
        );
        assert_eq!(offset_from_next("/v1/alerts"), None);
    }

    #[test]
    fn created_utc_parses_rfc3339() {
        let (alerts, _) = parse_alerts_page(SAMPLE).expect("parses");
        let t = alerts[0].created_utc().expect("timestamp parses");
        assert_eq!(t.to_rfc3339_opts(SecondsFormat::Millis, true), "2026-07-13T15:21:12.874Z");
    }

    #[test]
    fn incomplete_auth_is_rejected_before_any_request() {
        let auth = AlertsAuth {
            email: "a@b.c".into(),
            token: String::new(),
            cloud_id: "cid".into(),
        };
        assert!(!auth.is_complete());
        assert!(fetch_recent(&auth, 10).is_err());
    }

    #[test]
    fn malformed_json_is_an_error_not_a_panic() {
        assert!(parse_alerts_page("not json").is_err());
    }

    /// Trimmed from a real response captured 2026-08-13. See the spec appendix.
    const SAMPLE_ALERT: &str = r#"{
      "id": "823106d9-c5b9-4900-be29-33025114eebc-1786652659622",
      "tinyId": "428315",
      "createdAt": "2026-08-13T20:24:19.622Z",
      "status": "closed",
      "priority": "P4",
      "acknowledged": false,
      "message": "xxxx",
      "source": "Grafana",
      "count": 1,
      "tags": ["Account: 123456789012", "App: reaper", "Environment: DEV1"],
      "extraProperties": {
        "alertname": "Read-OK-STATUS-Warning",
        "Panel_ID": "4",
        "Threshold": "85",
        "{{extraProperties}}": "{alertname=Read-OK-STATUS-Warning}"
      },
      "description": "Instance i-0abc123def4567890 is unhealthy",
      "closeTime": "2026-08-13T20:25:19.616Z"
    }"#;

    #[test]
    fn a_single_alert_carries_its_description_and_extra_properties() {
        let a = parse_single_alert(SAMPLE_ALERT).expect("parses");
        assert_eq!(a.tiny_id, "428315");
        assert_eq!(a.status, "closed");
        assert_eq!(a.description, "Instance i-0abc123def4567890 is unhealthy");
        assert_eq!(a.extra.get("alertname").map(String::as_str), Some("Read-OK-STATUS-Warning"));
        assert_eq!(a.account, "123456789012");
        assert_eq!(a.environment, "DEV1");
        // The feed carries this unrendered-template key verbatim. A later task
        // must never MATCH against it, but parsing must not silently drop it
        // either — a key-based filter added here would be invisible otherwise.
        assert_eq!(
            a.extra.get("{{extraProperties}}").map(String::as_str),
            Some("{alertname=Read-OK-STATUS-Warning}")
        );
    }

    #[test]
    fn non_string_extra_properties_are_dropped_not_fatal() {
        // A numeric or nested value must not fail the whole alert.
        let body = r#"{"id":"x","extraProperties":{"a":"1","b":2,"c":{"d":"e"}}}"#;
        let a = parse_single_alert(body).expect("parses");
        assert_eq!(a.extra.get("a").map(String::as_str), Some("1"));
        assert!(a.extra.get("b").is_none());
        assert!(a.extra.get("c").is_none());
    }

    #[test]
    fn an_alert_with_no_extra_properties_at_all_still_parses() {
        let a = parse_single_alert(r#"{"id":"x","status":"open"}"#).expect("parses");
        assert!(a.extra.is_empty());
        assert!(a.description.is_empty());
    }

    #[test]
    fn a_page_still_parses_with_the_new_fields_present() {
        let body = format!(r#"{{"values":[{SAMPLE_ALERT}]}}"#);
        let (alerts, next) = parse_alerts_page(&body).expect("parses");
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].description, "Instance i-0abc123def4567890 is unhealthy");
        assert!(next.is_none());
    }

    #[test]
    fn the_data_envelope_is_still_accepted() {
        let body = format!(r#"{{"data":[{SAMPLE_ALERT}]}}"#);
        let (alerts, _) = parse_alerts_page(&body).expect("parses");
        assert_eq!(alerts.len(), 1);
    }

    #[test]
    fn an_incomplete_auth_is_refused_before_any_request() {
        let auth = AlertsAuth::default();
        assert!(fetch_latest(&auth, 10).is_err());
        assert!(fetch_alert(&auth, "abc").is_err());
        assert!(acknowledge_alert(&auth, "abc").is_err());
    }

    #[test]
    fn an_alert_id_with_a_slash_is_refused() {
        // The id is interpolated into a URL path. A traversal in it would aim
        // the request — including the acknowledge POST — at another endpoint.
        let auth = AlertsAuth {
            email: "a@b.c".into(),
            token: "t".into(),
            cloud_id: "cloud".into(),
        };
        assert!(fetch_alert(&auth, "../schedules").is_err());
        assert!(acknowledge_alert(&auth, "a/b").is_err());
        assert!(fetch_alert(&auth, "has space").is_err());
    }
}

#[cfg(test)]
mod window_tests {
    use super::*;

    fn at(created: &str, status: &str) -> Alert {
        Alert {
            id: format!("{created}-{status}"),
            created_at: created.to_string(),
            status: status.to_string(),
            ..Default::default()
        }
    }

    /// One hour ago and three hours ago, against a two-hour window.
    const RECENT: &str = "2026-08-30T11:00:00Z";
    const OLD: &str = "2026-08-30T09:00:00Z";
    const NOW: &str = "2026-08-30T12:00:00Z";

    fn cutoff() -> chrono::DateTime<Utc> {
        chrono::DateTime::parse_from_rfc3339(NOW)
            .expect("valid")
            .with_timezone(&Utc)
            - Duration::minutes(120)
    }

    #[test]
    fn an_open_alert_older_than_the_window_is_still_shown() {
        // The whole point: an alert acknowledged two hours ago and never
        // closed is the one most worth seeing, and it used to vanish the
        // moment it aged past the window.
        assert!(retain_in_window(&at(OLD, "open"), cutoff()));
    }

    #[test]
    fn an_acknowledged_alert_counts_as_open() {
        // `acknowledged` is a separate field from `status`; acking does not
        // close anything. This is exactly the alert that went missing.
        let mut a = at(OLD, "open");
        a.acknowledged = true;
        assert!(retain_in_window(&a, cutoff()));
    }

    #[test]
    fn a_closed_alert_older_than_the_window_is_dropped() {
        // Closed alerts are history, and history is what the window is for.
        assert!(!retain_in_window(&at(OLD, "closed"), cutoff()));
    }

    #[test]
    fn a_closed_alert_inside_the_window_is_shown() {
        assert!(retain_in_window(&at(RECENT, "closed"), cutoff()));
    }

    #[test]
    fn an_unparseable_timestamp_is_kept_whatever_its_status() {
        // Pre-existing rule, and it still holds: better a visible odd row
        // than a silently missing alert.
        assert!(retain_in_window(&at("not-a-date", "closed"), cutoff()));
        assert!(retain_in_window(&at("", "closed"), cutoff()));
    }

    #[test]
    fn paging_stops_on_a_page_whose_closed_alerts_are_all_past_the_cutoff() {
        // The walk must still terminate. Open alerts are carried by the
        // `query=status:open` pass, so this one stops exactly where it did
        // before: the first page whose oldest row predates the cutoff.
        assert!(page_is_past_cutoff(Some(
            chrono::DateTime::parse_from_rfc3339(OLD)
                .expect("valid")
                .with_timezone(&Utc)
        ), cutoff()));
        assert!(!page_is_past_cutoff(Some(
            chrono::DateTime::parse_from_rfc3339(RECENT)
                .expect("valid")
                .with_timezone(&Utc)
        ), cutoff()));
        // Nothing parseable on the page says nothing about the cutoff, so
        // keep walking rather than stopping early on a malformed row.
        assert!(!page_is_past_cutoff(None, cutoff()));
    }

    #[test]
    fn notes_are_read_and_an_unreadable_reply_is_an_error_not_no_notes() {
        let body = r#"{"data":[{"note":"grown +1TB","owner":"a@b","createdAt":"2026-11-01T18:00:00Z"},{"text":"x"}]}"#;
        let n = parse_notes(body).unwrap();
        assert_eq!(n.len(), 2);
        assert_eq!(n[0].note, "grown +1TB");
        assert_eq!(n[0].owner, "a@b");
        assert_eq!(n[1].note, "x");
        assert!(parse_notes(r#"{"data":[]}"#).unwrap().is_empty());
        assert!(parse_notes("[]").unwrap().is_empty());
        let v = parse_notes(r#"{"values":[{"note":"n","owner":"o","createdAt":"t"}]}"#).unwrap();
        assert_eq!(v[0].note, "n");
        let e = parse_notes(r#"{"oops":1}"#).unwrap_err().to_string();
        assert!(e.contains("oops"), "{e}");
        assert!(parse_notes("not json").is_err());
    }

    #[test]
    fn close_alert_refuses_a_bad_id() {
        let auth = AlertsAuth {
            email: "a@b.c".into(),
            token: "tok".into(),
            cloud_id: "cid".into(),
        };
        for bad in ["", "a/b", "a b", "../x", "a?b"] {
            assert!(close_alert(&auth, bad).is_err(), "{bad:?}");
        }
    }
}
