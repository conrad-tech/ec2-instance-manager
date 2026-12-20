//! "Am I the current on-call?" — one GET against the JSM Ops schedule.
//!
//! This does **not** decide whether reaper is remediated. It selects the
//! handling: on call the app acknowledges the alert, waits longer, and
//! escalates on failure; off call it never acknowledges (that would suppress
//! the real on-call engineer's page), waits less, and sends one quiet
//! message. A failed lookup is therefore not fatal — the caller treats it as
//! off call, which is the conservative direction on both axes.

use crate::alerts::AlertsAuth;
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
    fn walk(v: &serde_json::Value, needle: &str) -> bool {
        match v {
            serde_json::Value::String(s) => s.trim() == needle,
            serde_json::Value::Array(a) => a.iter().any(|x| walk(x, needle)),
            serde_json::Value::Object(o) => o.values().any(|x| walk(x, needle)),
            _ => false,
        }
    }
    walk(&value, needle)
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
    with_retries(LOOKUP_ATTEMPTS, LOOKUP_BACKOFF, std::thread::sleep, || {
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
    })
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
