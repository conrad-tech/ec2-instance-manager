//! "Am I the current on-call?" — one GET against the JSM Ops schedule.
//!
//! This does **not** decide whether reaper is remediated. It selects the
//! handling: on call the app acknowledges the alert, waits longer, and
//! escalates on failure; off call it never acknowledges (that would suppress
//! the real on-call engineer's page), waits less, and sends one quiet
//! message. A failed lookup is therefore not fatal — the caller treats it as
//! off call, which is the conservative direction on both axes.

use crate::alerts::AlertsAuth;
use std::sync::{Mutex, OnceLock};

use chrono::{DateTime, Duration, Utc};

use crate::error::{AppError, Result};

/// True when `id` appears anywhere in the JSON body as a complete string
/// value. Matched by walking every string rather than at a fixed path: the
/// on-call response has carried the participant list under several different
/// keys, and `oncall_probe.sh` resolves it the same way for the same reason.
pub fn response_mentions(body: &str, id: &str) -> bool {
    let needle = id.trim();
    if needle.is_empty() {
        return false;
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return false;
    };
    value_mentions(&value, needle)
}

fn value_mentions(v: &serde_json::Value, needle: &str) -> bool {
    match v {
        serde_json::Value::String(s) => s.trim() == needle,
        serde_json::Value::Array(a) => a.iter().any(|x| value_mentions(x, needle)),
        serde_json::Value::Object(o) => o.values().any(|x| value_mentions(x, needle)),
        _ => false,
    }
}

/// Ask the schedule whether `account_id` currently holds the pager.
///
/// `Err` means the question could not be answered — a 403, an outage, a
/// missing config value — and is deliberately distinct from `Ok(false)`.
pub fn is_on_call(auth: &AlertsAuth, schedule_id: &str, account_id: &str) -> Result<bool> {
    if !auth.is_complete() {
        return Err(AppError::InvalidArgument(
            "on-call: email, token and cloud id must all be set".to_string(),
        ));
    }
    if schedule_id.trim().is_empty() || account_id.trim().is_empty() {
        return Err(AppError::InvalidArgument(
            "on-call: schedule_id and account_id must be resolvable (Windows Credential \
             Manager, or SCHEDULE_ID/MY_ID in the environment)"
                .to_string(),
        ));
    }
    let live = with_retries(LOOKUP_ATTEMPTS, LOOKUP_BACKOFF, std::thread::sleep, || {
        let body = crate::alerts::fetch_on_calls(auth, schedule_id.trim())?;
        // A body that is not JSON (a gateway's HTML error page that still
        // came back 200, say) is a failed lookup, not "nobody is on call".
        // `response_mentions` alone would report it as `false`.
        if serde_json::from_str::<serde_json::Value>(&body).is_err() {
            return Err(AppError::Parse(
                "on-call: response was not valid JSON".to_string(),
            ));
        }
        Ok(response_mentions(&body, account_id))
    });
    let key = (schedule_id.trim().to_string(), account_id.trim().to_string());
    match live {
        Ok(v) => {
            refresh_shifts_if_stale(auth, &key);
            Ok(v)
        }
        // Still failing after the retries: trust the cached schedule rather
        // than reporting "off call" to somebody who is on call. With no
        // cache the original error stands.
        Err(e) => match cached_answer(&key, Utc::now()) {
            Some(v) => Ok(v),
            None => Err(e),
        },
    }
}

/// How often the cached schedule is re-read while a shift is live or near.
const SHIFTS_REFRESH_ACTIVE: Duration = Duration::hours(2);

/// ...and when none of the next [`QUIET_LOOKAHEAD`] holds a shift.
const SHIFTS_REFRESH_QUIET: Duration = Duration::hours(24);

/// A stretch this long with no shift in it counts as a quiet week.
const QUIET_LOOKAHEAD: Duration = Duration::days(7);

/// How long to leave the cached schedule alone. Every 2 hours when on call
/// now or with a shift starting within the week; once a day when the whole
/// coming week is free, since nothing about it is likely to change often.
fn refresh_interval(shifts: &[Shift], now: DateTime<Utc>) -> Duration {
    let busy = shifts.iter().any(|s| s.end > now && s.start < now + QUIET_LOOKAHEAD);
    if busy { SHIFTS_REFRESH_ACTIVE } else { SHIFTS_REFRESH_QUIET }
}

/// How far ahead the timeline is requested.
const SHIFTS_MONTHS: u32 = 2;

/// One shift of `account_id`'s, from the schedule timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shift {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

struct ShiftCache {
    key: (String, String),
    fetched_at: DateTime<Utc>,
    shifts: Vec<Shift>,
}

fn shift_cache() -> &'static Mutex<Option<ShiftCache>> {
    static CACHE: OnceLock<Mutex<Option<ShiftCache>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

/// Every period in a timeline response whose participant is `account_id`.
/// Periods are found by walking for `periods` arrays, because their nesting
/// under rotations has varied; each is matched the same way
/// [`response_mentions`] matches, so the participant key does not matter.
pub fn parse_shifts(body: &str, account_id: &str) -> Vec<Shift> {
    let needle = account_id.trim();
    let Ok(root) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    if needle.is_empty() {
        return Vec::new();
    }
    fn collect<'a>(v: &'a serde_json::Value, out: &mut Vec<&'a serde_json::Value>) {
        match v {
            serde_json::Value::Object(o) => {
                if let Some(serde_json::Value::Array(a)) = o.get("periods") {
                    out.extend(a.iter());
                }
                o.values().for_each(|x| collect(x, out));
            }
            serde_json::Value::Array(a) => a.iter().for_each(|x| collect(x, out)),
            _ => {}
        }
    }
    fn date(p: &serde_json::Value, key: &str) -> Option<DateTime<Utc>> {
        let s = p.get(key)?.as_str()?;
        DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc))
    }
    let mut periods = Vec::new();
    collect(&root, &mut periods);
    let mut shifts: Vec<Shift> = periods
        .into_iter()
        .filter(|p| value_mentions(p, needle))
        .filter_map(|p| {
            Some(Shift { start: date(p, "startDate")?, end: date(p, "endDate")? })
        })
        .collect();
    shifts.sort_by_key(|s| (s.start, s.end));
    shifts.dedup();
    shifts
}

/// The shift containing `now`, if any. Where shifts overlap (back-to-back
/// periods, an override on top) the latest end wins, so "until" is honest.
pub fn current_shift(shifts: &[Shift], now: DateTime<Utc>) -> Option<&Shift> {
    shifts.iter().filter(|s| s.start <= now && now < s.end).max_by_key(|s| s.end)
}

fn cached_answer(key: &(String, String), now: DateTime<Utc>) -> Option<bool> {
    let guard = shift_cache().lock().ok()?;
    let c = guard.as_ref().filter(|c| &c.key == key)?;
    Some(current_shift(&c.shifts, now).is_some())
}

/// When the current shift ends, from the cached schedule — `None` if not on
/// call by the cache, or nothing is cached yet.
pub fn on_call_until(schedule_id: &str, account_id: &str) -> Option<DateTime<Utc>> {
    let key = (schedule_id.trim().to_string(), account_id.trim().to_string());
    let guard = shift_cache().lock().ok()?;
    let c = guard.as_ref().filter(|c| c.key == key)?;
    current_shift(&c.shifts, Utc::now()).map(|s| s.end)
}

fn refresh_shifts_if_stale(auth: &AlertsAuth, key: &(String, String)) {
    let stale = match shift_cache().lock() {
        Ok(g) => match g.as_ref() {
            Some(c) => {
                let now = Utc::now();
                &c.key != key || now - c.fetched_at >= refresh_interval(&c.shifts, now)
            }
            None => true,
        },
        Err(_) => return,
    };
    if !stale {
        return;
    }
    // Same retries as the live check. A failure keeps the old cache: it is
    // better to lean on a slightly old schedule than on nothing.
    let fetched = with_retries(LOOKUP_ATTEMPTS, LOOKUP_BACKOFF, std::thread::sleep, || {
        let body = crate::alerts::fetch_timeline(auth, &key.0, SHIFTS_MONTHS)?;
        if serde_json::from_str::<serde_json::Value>(&body).is_err() {
            return Err(AppError::Parse("on-call: timeline was not valid JSON".to_string()));
        }
        Ok(parse_shifts(&body, &key.1))
    });
    if let (Ok(shifts), Ok(mut g)) = (fetched, shift_cache().lock()) {
        *g = Some(ShiftCache { key: key.clone(), fetched_at: Utc::now(), shifts });
    }
}

/// Total tries for one lookup. A single failed GET used to be taken as "not
/// on call", which on a real on-call shift meant no acknowledge and the
/// quieter off-call handling.
const LOOKUP_ATTEMPTS: u32 = 4;

/// Wait before the 2nd try; doubled before each one after that (1s, 2s, 4s —
/// about 7s of waiting in all, enough to ride out a brief Jira blip).
const LOOKUP_BACKOFF: std::time::Duration = std::time::Duration::from_secs(1);

/// Whether another try could change the answer. Bad configuration and
/// credential/permission/not-found rejections will fail identically, so
/// retrying them only delays the alert path.
fn is_retryable(e: &AppError) -> bool {
    match e {
        AppError::InvalidArgument(_) | AppError::NotFound(_) => false,
        AppError::CommandFailed { stderr, .. } => {
            !(stderr.contains("error: 400")
                || stderr.contains("error: 401")
                || stderr.contains("error: 403")
                || stderr.contains("error: 404"))
        }
        // Network trouble, a curl that would not spawn, a garbled body.
        AppError::Io(_) | AppError::Parse(_) => true,
    }
}

/// Run `op` up to `attempts` times, sleeping `backoff`, then twice that, and
/// so on between tries. Returns the first success, or the last error — or
/// the first non-retryable one straight away. `sleep` is injected so the
/// tests do not wait.
fn with_retries<T>(
    attempts: u32,
    backoff: std::time::Duration,
    sleep: impl Fn(std::time::Duration),
    mut op: impl FnMut() -> Result<T>,
) -> Result<T> {
    let attempts = attempts.max(1);
    let mut delay = backoff;
    let mut tries = 1;
    loop {
        match op() {
            Ok(v) => return Ok(v),
            Err(e) if tries >= attempts || !is_retryable(&e) => return Err(e),
            Err(_) => {
                sleep(delay);
                delay *= 2;
                tries += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "557058:abc-123";

    #[test]
    fn the_id_is_found_wherever_it_sits_in_the_response() {
        // Matched anywhere rather than at a guessed path, because the
        // on-call response shape has changed across API versions.
        let flat = format!(r#"{{"data":{{"onCallParticipants":["{ME}"]}}}}"#);
        assert!(response_mentions(&flat, ME));

        let nested = format!(
            r#"{{"values":[{{"recipient":{{"id":"{ME}","type":"user"}}}}]}}"#
        );
        assert!(response_mentions(&nested, ME));

        let as_key_value = format!(r#"{{"a":{{"b":{{"c":"{ME}"}}}}}}"#);
        assert!(response_mentions(&as_key_value, ME));
    }

    #[test]
    fn somebody_else_on_call_is_not_a_match() {
        let body = r#"{"data":{"onCallParticipants":["557058:someone-else"]}}"#;
        assert!(!response_mentions(body, ME));
    }

    #[test]
    fn an_empty_rotation_is_not_a_match() {
        assert!(!response_mentions(r#"{"data":{"onCallParticipants":[]}}"#, ME));
    }

    #[test]
    fn a_partial_id_does_not_match() {
        // Substring matching would make "abc" match "abc-123".
        let body = format!(r#"{{"x":["{ME}"]}}"#);
        assert!(!response_mentions(&body, "557058:abc"));
    }

    #[test]
    fn an_unparseable_body_is_not_a_match() {
        assert!(!response_mentions("<html>403 Forbidden</html>", ME));
    }

    fn transient() -> AppError {
        AppError::CommandFailed {
            program: "curl".into(),
            args: vec![],
            stderr: "curl: (22) The requested URL returned error: 503".into(),
        }
    }

    #[test]
    fn a_transient_failure_is_retried_until_it_succeeds() {
        let calls = std::cell::Cell::new(0);
        let r = with_retries(3, std::time::Duration::ZERO, |_| {}, || {
            calls.set(calls.get() + 1);
            if calls.get() < 3 { Err(transient()) } else { Ok(true) }
        });
        assert!(r.unwrap());
        assert_eq!(calls.get(), 3);
    }

    #[test]
    fn it_gives_up_after_the_last_attempt_with_the_error() {
        let calls = std::cell::Cell::new(0);
        let r: Result<bool> = with_retries(3, std::time::Duration::ZERO, |_| {}, || {
            calls.set(calls.get() + 1);
            Err(transient())
        });
        assert!(r.is_err());
        assert_eq!(calls.get(), 3);
    }

    #[test]
    fn a_permission_error_is_not_retried() {
        let calls = std::cell::Cell::new(0);
        let r: Result<bool> = with_retries(3, std::time::Duration::ZERO, |_| {}, || {
            calls.set(calls.get() + 1);
            Err(AppError::CommandFailed {
                program: "curl".into(),
                args: vec![],
                stderr: "curl: (22) The requested URL returned error: 403".into(),
            })
        });
        assert!(r.is_err());
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn the_wait_doubles_between_tries() {
        let waits = std::cell::RefCell::new(vec![]);
        let _: Result<bool> = with_retries(
            3,
            std::time::Duration::from_secs(1),
            |d| waits.borrow_mut().push(d.as_secs()),
            || Err(transient()),
        );
        assert_eq!(*waits.borrow(), vec![1, 2]);
    }

    const TIMELINE: &str = r#"{"data":{"finalTimeline":{"rotations":[
        {"id":"r1","periods":[
          {"startDate":"2026-12-18T16:00:00Z","endDate":"2026-12-19T23:32:00Z","recipient":{"id":"557058:abc-123","type":"user"}},
          {"startDate":"2026-12-19T23:32:00Z","endDate":"2026-12-21T07:00:00Z","recipient":{"id":"557058:abc-123","type":"user"}},
          {"startDate":"2026-12-21T07:00:00Z","endDate":"2026-12-28T07:00:00Z","recipient":{"id":"557058:other","type":"user"}}]}]}}}"#;

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn only_my_periods_are_read_from_the_timeline() {
        let shifts = parse_shifts(TIMELINE, ME);
        assert_eq!(shifts.len(), 2);
        assert!(parse_shifts(TIMELINE, "nobody").is_empty());
        assert!(parse_shifts("<html>", ME).is_empty());
    }

    #[test]
    fn the_current_shift_gives_the_end_of_the_run() {
        let shifts = parse_shifts(TIMELINE, ME);
        let now = at("2026-12-19T12:00:00Z");
        assert_eq!(current_shift(&shifts, now).unwrap().end, at("2026-12-19T23:32:00Z"));
        // Between shifts and after the last one: not on call.
        assert!(current_shift(&shifts, at("2026-12-21T08:00:00Z")).is_none());
        assert!(current_shift(&shifts, at("2026-12-17T00:00:00Z")).is_none());
        // The end is exclusive: at the boundary the next period takes over.
        let boundary = at("2026-12-19T23:32:00Z");
        assert_eq!(current_shift(&shifts, boundary).unwrap().end, at("2026-12-21T07:00:00Z"));
    }

    #[test]
    fn refresh_is_every_two_hours_near_a_shift_and_daily_when_the_week_is_free() {
        let shifts = parse_shifts(TIMELINE, ME);
        let two = Duration::hours(2);
        let day = Duration::hours(24);
        // On call now.
        assert_eq!(refresh_interval(&shifts, at("2026-12-19T12:00:00Z")), two);
        // Off call, but a shift is under a week away (starts 12-18).
        assert_eq!(refresh_interval(&shifts, at("2026-12-12T00:00:00Z")), two);
        // Shifts all over, nothing in the coming 7 days.
        assert_eq!(refresh_interval(&shifts, at("2026-12-21T08:00:00Z")), day);
        // No shifts cached at all.
        assert_eq!(refresh_interval(&[], at("2026-12-19T12:00:00Z")), day);
    }

    #[test]
    fn a_blank_account_id_never_matches() {
        // Otherwise a missing config value would report "on call" against
        // any response containing an empty string.
        let body = format!(r#"{{"x":["{ME}",""]}}"#);
        assert!(!response_mentions(&body, ""));
        assert!(!response_mentions(&body, "   "));
    }

    #[test]
    fn an_incomplete_auth_is_an_error_not_a_false() {
        // "the lookup failed" must stay distinguishable from "not on call":
        // they take the same path today but are logged differently.
        let auth = crate::alerts::AlertsAuth::default();
        assert!(is_on_call(&auth, "sched", "me").is_err());
    }

    #[test]
    fn a_blank_schedule_id_is_an_error() {
        let auth = crate::alerts::AlertsAuth {
            email: "a@b.c".into(),
            token: "t".into(),
            cloud_id: "cloud".into(),
        };
        assert!(is_on_call(&auth, "", "me").is_err());
        assert!(is_on_call(&auth, "sched", "").is_err());
    }
}
