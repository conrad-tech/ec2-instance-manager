//! Pure model for a multi-user Bastion New User batch: entries, validation,
//! expansion into one job per (user, environment), and the final report.

use crate::vault_health::Tone;

/// One environment: an account plus its `MMODAL_ENV` value.
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub struct EnvKey {
    pub account_id: String,
    pub env: String,
}

/// One user row in the dialog.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct UserEntry {
    pub username: String,
    pub tickets: Vec<String>,
    pub envs: Vec<EnvKey>,
}

/// The bastion pair chosen for one environment.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EnvBastions {
    pub key: EnvKey,
    pub primary_id: String,
    pub secondary_id: String,
}

/// One unit of work: create one user in one environment.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct BatchJob {
    pub username: String,
    pub tickets: Vec<String>,
    pub key: EnvKey,
    pub primary_id: String,
    pub secondary_id: String,
}

impl BatchJob {
    /// The tickets as one string, `ABC-1, DEF-2`.
    pub fn ticket_subject(&self) -> String {
        self.tickets.join(", ")
    }
}

/// The outcome of one job.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct JobResult {
    pub username: String,
    pub key: EnvKey,
    pub ok: bool,
    pub message: String,
    pub details: Option<String>,
}

/// Lowercase first character (`a-z` or `_`), then `a-z 0-9 _ . -`.
pub fn valid_username(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | '-'))
}

/// Every environment any user selected, first-seen order, no repeats.
pub fn union_envs(users: &[UserEntry]) -> Vec<EnvKey> {
    let mut out: Vec<EnvKey> = Vec::new();
    for key in users.iter().flat_map(|u| u.envs.iter()) {
        if !out.contains(key) {
            out.push(key.clone());
        }
    }
    out
}

/// A user's non-blank tickets, trimmed and upper-cased.
fn normalized_tickets(user: &UserEntry) -> Vec<String> {
    user.tickets
        .iter()
        .map(|t| t.trim().to_uppercase())
        .filter(|t| !t.is_empty())
        .collect()
}

/// Checks the whole batch before anything runs.
pub fn validate(users: &[UserEntry], bastions: &[EnvBastions]) -> Result<(), String> {
    if users.is_empty() {
        return Err("Add at least one user.".into());
    }
    let mut seen: Vec<&str> = Vec::new();
    for u in users {
        let name = u.username.trim();
        if !valid_username(name) {
            return Err(format!("'{name}' is not a valid username."));
        }
        if seen.contains(&name) {
            return Err(format!("Username '{name}' appears more than once."));
        }
        seen.push(name);
        if u.envs.is_empty() {
            return Err(format!("User '{name}' has no environment selected."));
        }
        for t in normalized_tickets(u) {
            crate::jira::validate_issue_key(&t)
                .map_err(|_| format!("'{t}' is not a valid ticket key (user '{name}')."))?;
        }
    }
    for key in union_envs(users) {
        match bastions.iter().find(|b| b.key == key) {
            Some(b) if !b.primary_id.trim().is_empty() && !b.secondary_id.trim().is_empty() => {}
            _ => {
                return Err(format!(
                    "Environment {} needs both a primary and a secondary bastion.",
                    key.env
                ))
            }
        }
    }
    Ok(())
}

/// One job per user per selected environment: user order, then env order.
/// Assumes `validate` passed; an environment without bastions is skipped.
pub fn expand_jobs(users: &[UserEntry], bastions: &[EnvBastions]) -> Vec<BatchJob> {
    let mut jobs = Vec::new();
    for u in users {
        let tickets = normalized_tickets(u);
        for key in &u.envs {
            if let Some(b) = bastions.iter().find(|b| &b.key == key) {
                jobs.push(BatchJob {
                    username: u.username.trim().to_string(),
                    tickets: tickets.clone(),
                    key: key.clone(),
                    primary_id: b.primary_id.clone(),
                    secondary_id: b.secondary_id.clone(),
                });
            }
        }
    }
    jobs
}

/// One entry per distinct (environment, primary, secondary), first-seen
/// order: the bastion pairs to bring into line before anyone is created.
pub fn distinct_pairs(jobs: &[BatchJob]) -> Vec<(EnvKey, String, String)> {
    let mut out: Vec<(EnvKey, String, String)> = Vec::new();
    for j in jobs {
        let pair = (j.key.clone(), j.primary_id.clone(), j.secondary_id.clone());
        if !out.contains(&pair) {
            out.push(pair);
        }
    }
    out
}

/// Remove every queued job for `key`, returning one failed result per job
/// (queue order). Other environments' jobs keep their order.
pub fn fail_env(
    jobs: &mut std::collections::VecDeque<BatchJob>,
    key: &EnvKey,
    reason: &str,
) -> Vec<JobResult> {
    let mut failed = Vec::new();
    jobs.retain(|j| {
        if &j.key == key {
            failed.push(JobResult {
                username: j.username.clone(),
                key: j.key.clone(),
                ok: false,
                message: reason.to_string(),
                details: None,
            });
            false
        } else {
            true
        }
    });
    failed
}

/// Report lines, headline first, then failures, then successes (each in queue order).
pub fn order_report(results: &[JobResult]) -> Vec<(String, Tone)> {
    let failed = results.iter().filter(|r| !r.ok).count();
    let mut out = Vec::with_capacity(results.len() + 1);
    out.push(if failed > 0 {
        (format!("{failed} of {} failed", results.len()), Tone::Bad)
    } else {
        (format!("All {} created", results.len()), Tone::Good)
    });
    for r in results.iter().filter(|r| !r.ok) {
        out.push((
            format!("FAILED  {} @ {}: {}", r.username, r.key.env, r.message),
            Tone::Bad,
        ));
    }
    for r in results.iter().filter(|r| r.ok) {
        out.push((format!("OK      {} @ {}", r.username, r.key.env), Tone::Plain));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(a: &str, e: &str) -> EnvKey {
        EnvKey { account_id: a.into(), env: e.into() }
    }
    fn user(name: &str, tickets: &[&str], envs: Vec<EnvKey>) -> UserEntry {
        UserEntry {
            username: name.into(),
            tickets: tickets.iter().map(|t| t.to_string()).collect(),
            envs,
        }
    }
    fn bast(key: EnvKey, p: &str, s: &str) -> EnvBastions {
        EnvBastions { key, primary_id: p.into(), secondary_id: s.into() }
    }
    fn res(u: &str, key: EnvKey, ok: bool) -> JobResult {
        JobResult { username: u.into(), key, ok, message: "msg".into(), details: None }
    }

    #[test]
    fn username_rules() {
        assert!(valid_username("jane.doe"));
        assert!(valid_username("_svc-1"));
        assert!(!valid_username("Jane"));
        assert!(!valid_username("1abc"));
        assert!(!valid_username(""));
        assert!(!valid_username("a b"));
    }

    #[test]
    fn union_dedupes_in_first_seen_order() {
        let users = vec![
            user("a", &[], vec![k("A", "DEV1"), k("B", "QA")]),
            user("b", &[], vec![k("A", "DEV1")]),
        ];
        assert_eq!(union_envs(&users), vec![k("A", "DEV1"), k("B", "QA")]);
    }

    fn good() -> (Vec<UserEntry>, Vec<EnvBastions>) {
        (
            vec![user("jane", &["abc-12"], vec![k("A", "DEV1")])],
            vec![bast(k("A", "DEV1"), "i-1", "i-2")],
        )
    }

    #[test]
    fn validate_ok() {
        let (u, b) = good();
        assert!(validate(&u, &b).is_ok());
    }

    #[test]
    fn validate_duplicate_usernames_after_trim() {
        let (_, b) = good();
        let u = vec![
            user("a ", &[], vec![k("A", "DEV1")]),
            user("a", &[], vec![k("A", "DEV1")]),
        ];
        assert!(validate(&u, &b).is_err());
    }

    #[test]
    fn validate_user_without_envs_names_user() {
        let (_, b) = good();
        let u = vec![user("jane", &[], vec![])];
        assert!(validate(&u, &b).unwrap_err().contains("jane"));
    }

    #[test]
    fn validate_blank_bastion_names_env() {
        let (u, _) = good();
        for (p, s) in [("", "i-2"), ("i-1", " ")] {
            let b = vec![bast(k("A", "DEV1"), p, s)];
            assert!(validate(&u, &b).unwrap_err().contains("DEV1"));
        }
    }

    #[test]
    fn validate_bad_ticket_and_blank_ticket() {
        let (_, b) = good();
        let u = vec![user("jane", &["abc"], vec![k("A", "DEV1")])];
        assert!(validate(&u, &b).is_err());
        let u = vec![user("jane", &["  ", ""], vec![k("A", "DEV1")])];
        assert!(validate(&u, &b).is_ok());
    }

    #[test]
    fn validate_bad_username() {
        let (_, b) = good();
        let u = vec![user("Jane", &[], vec![k("A", "DEV1")])];
        assert!(validate(&u, &b).unwrap_err().contains("Jane"));
    }

    #[test]
    fn expand_orders_by_user_then_env() {
        let users = vec![
            user(" u1 ", &["abc-1", " ", "def-2"], vec![k("A", "DEV1"), k("B", "QA")]),
            user("u2", &[], vec![k("B", "QA")]),
        ];
        let b = vec![
            bast(k("A", "DEV1"), "p1", "s1"),
            bast(k("B", "QA"), "p2", "s2"),
        ];
        let jobs = expand_jobs(&users, &b);
        assert_eq!(jobs.len(), 3);
        assert_eq!(jobs[0].username, "u1");
        assert_eq!(jobs[0].key, k("A", "DEV1"));
        assert_eq!(jobs[0].primary_id, "p1");
        assert_eq!(jobs[0].tickets, vec!["ABC-1", "DEF-2"]);
        assert_eq!(jobs[0].ticket_subject(), "ABC-1, DEF-2");
        assert_eq!(jobs[1].key, k("B", "QA"));
        assert_eq!(jobs[1].secondary_id, "s2");
        assert_eq!(jobs[2].username, "u2");
    }

    #[test]
    fn report_puts_failures_first_with_headline() {
        let r = vec![
            res("a", k("A", "DEV1"), true),
            res("b", k("A", "DEV1"), false),
            res("c", k("A", "QA"), true),
            res("d", k("A", "QA"), false),
        ];
        let out = order_report(&r);
        assert_eq!(out[0], ("2 of 4 failed".to_string(), Tone::Bad));
        assert_eq!(out[1], ("FAILED  b @ DEV1: msg".to_string(), Tone::Bad));
        assert_eq!(out[2], ("FAILED  d @ QA: msg".to_string(), Tone::Bad));
        assert_eq!(out[3], ("OK      a @ DEV1".to_string(), Tone::Plain));
        assert_eq!(out[4], ("OK      c @ QA".to_string(), Tone::Plain));
    }

    fn job(u: &str, key: EnvKey, p: &str, s: &str) -> BatchJob {
        BatchJob {
            username: u.into(),
            tickets: vec![],
            key,
            primary_id: p.into(),
            secondary_id: s.into(),
        }
    }

    #[test]
    fn distinct_pairs_collapses_shared_env_and_bastions() {
        let jobs = vec![
            job("a", k("A", "DEV1"), "p1", "s1"),
            job("b", k("A", "DEV1"), "p1", "s1"),
            job("c", k("B", "QA"), "p2", "s2"),
        ];
        assert_eq!(
            distinct_pairs(&jobs),
            vec![
                (k("A", "DEV1"), "p1".to_string(), "s1".to_string()),
                (k("B", "QA"), "p2".to_string(), "s2".to_string()),
            ]
        );
    }

    #[test]
    fn distinct_pairs_keeps_one_env_with_two_bastion_pairs() {
        let jobs = vec![
            job("a", k("A", "DEV1"), "p1", "s1"),
            job("b", k("A", "DEV1"), "p9", "s1"),
        ];
        assert_eq!(distinct_pairs(&jobs).len(), 2);
    }

    #[test]
    fn fail_env_removes_only_that_env_and_reports_each() {
        let mut q: std::collections::VecDeque<BatchJob> = vec![
            job("a", k("A", "DEV1"), "p1", "s1"),
            job("b", k("B", "QA"), "p2", "s2"),
            job("c", k("A", "DEV1"), "p1", "s1"),
            job("d", k("B", "QA"), "p2", "s2"),
        ]
        .into();
        let out = fail_env(&mut q, &k("A", "DEV1"), "bastions not in sync: boom");
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].username, "a");
        assert_eq!(out[1].username, "c");
        for r in &out {
            assert!(!r.ok);
            assert!(r.message.contains("bastions not in sync: boom"));
            assert_eq!(r.key, k("A", "DEV1"));
            assert!(r.details.is_none());
        }
        let left: Vec<&str> = q.iter().map(|j| j.username.as_str()).collect();
        assert_eq!(left, vec!["b", "d"]);
        assert!(fail_env(&mut q, &k("Z", "NONE"), "x").is_empty());
        assert_eq!(q.len(), 2);
    }

    #[test]
    fn report_all_ok_headline() {
        let r = vec![res("a", k("A", "DEV1"), true), res("b", k("A", "DEV1"), true)];
        assert_eq!(order_report(&r)[0], ("All 2 created".to_string(), Tone::Good));
    }
}
