//! Scripts -> Update Tag: pure helpers (what is targeted, what is allowed).
//!
//! No AWS and no egui here; the GUI makes the one `create-tags` call.

use crate::models::Instance;
use crate::script_env::env_eq;
use std::collections::BTreeSet;

/// EC2's own limits on a tag.
pub const MAX_KEY_LEN: usize = 128;
pub const MAX_VALUE_LEN: usize = 256;

/// The tag that names an instance's application group.
pub const APP_TAG: &str = "ApplicationName";

/// Which instances a run is aimed at.
#[derive(Clone, Debug, Default)]
pub struct Scope {
    /// `MMODAL_ENV` picked from the dropdown; `None` = any environment.
    pub env: Option<String>,
    /// `ApplicationName` picked from the dropdown; `None` = any application.
    pub app: Option<String>,
    pub running: bool,
    pub stopped: bool,
}

impl Scope {
    /// Nothing is a target until an environment or an application is picked:
    /// an untouched dialog must never mean "every instance in the account".
    pub fn is_aimed(&self) -> bool {
        self.env.is_some() || self.app.is_some()
    }
}

fn app_of(i: &Instance) -> &str {
    i.tags.get(APP_TAG).map(String::as_str).unwrap_or("").trim()
}

/// The instances `scope` aims at, in a stable order (application, name, id).
pub fn matches<'a>(instances: &'a [Instance], scope: &Scope) -> Vec<&'a Instance> {
    if !scope.is_aimed() {
        return Vec::new();
    }
    let mut out: Vec<&Instance> = instances
        .iter()
        .filter(|i| {
            let state_ok = (scope.running && i.state.eq_ignore_ascii_case("running"))
                || (scope.stopped && i.state.eq_ignore_ascii_case("stopped"));
            let env_ok = scope
                .env
                .as_deref()
                .is_none_or(|e| i.env.as_deref().is_some_and(|t| env_eq(t, e)));
            let app_ok = scope.app.as_deref().is_none_or(|a| env_eq(app_of(i), a));
            state_ok && env_ok && app_ok
        })
        .collect();
    out.sort_by(|a, b| {
        app_of(a)
            .to_ascii_lowercase()
            .cmp(&app_of(b).to_ascii_lowercase())
            .then_with(|| {
                a.name
                    .as_deref()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .cmp(&b.name.as_deref().unwrap_or("").to_ascii_lowercase())
            })
            .then_with(|| a.instance_id.cmp(&b.instance_id))
    });
    out
}

/// Distinct `MMODAL_ENV` values among `instances`, case-folded to the first
/// spelling seen, sorted.
pub fn environments(instances: &[Instance]) -> Vec<String> {
    distinct(instances.iter().filter_map(|i| i.env.as_deref()))
}

/// Distinct `ApplicationName` values among `instances` (optionally only those
/// in `env`), sorted.
pub fn applications(instances: &[Instance], env: Option<&str>) -> Vec<String> {
    distinct(
        instances
            .iter()
            .filter(|i| env.is_none_or(|e| i.env.as_deref().is_some_and(|t| env_eq(t, e))))
            .map(app_of),
    )
}

/// Every tag key on `instances` the app may write: `aws:` keys are reserved
/// by AWS and cannot be edited, so they are not offered.
pub fn tag_keys(instances: &[Instance]) -> Vec<String> {
    let set: BTreeSet<&str> = instances
        .iter()
        .flat_map(|i| i.tags.keys().map(String::as_str))
        .filter(|k| !k.trim().is_empty() && !is_reserved_key(k))
        .collect();
    set.into_iter().map(str::to_string).collect()
}

/// Distinct values `key` already holds on `instances` (most useful as the
/// suggestions beside the value box).
pub fn values_in_use(instances: &[Instance], key: &str) -> Vec<String> {
    distinct(instances.iter().filter_map(|i| i.tags.get(key).map(String::as_str)))
}

fn distinct<'a>(it: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for v in it {
        let v = v.trim();
        if !v.is_empty() && !seen.iter().any(|s| env_eq(s, v)) {
            seen.push(v.to_string());
        }
    }
    seen.sort_by_key(|s| s.to_ascii_lowercase());
    seen
}

/// `aws:` keys belong to AWS (case-insensitively) and EC2 refuses to write them.
pub fn is_reserved_key(key: &str) -> bool {
    key.trim_start().to_ascii_lowercase().starts_with("aws:")
}

/// Why `key` cannot be written, or `Ok`.
pub fn check_key(key: &str) -> Result<(), String> {
    if key.trim().is_empty() {
        return Err("pick a tag".to_string());
    }
    if key != key.trim() {
        return Err("tag name has leading or trailing spaces".to_string());
    }
    if key.chars().count() > MAX_KEY_LEN {
        return Err(format!("tag name is longer than {MAX_KEY_LEN} characters"));
    }
    if is_reserved_key(key) {
        return Err("tag names starting with aws: are reserved".to_string());
    }
    if key.chars().any(char::is_control) {
        return Err("tag name has a control character".to_string());
    }
    Ok(())
}

/// Why `value` cannot be written, or `Ok`. A blank value is refused: setting
/// a tag to nothing is almost never what was meant, and removing a tag is a
/// different action.
pub fn check_value(value: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        return Err("type the new value".to_string());
    }
    if value != value.trim() {
        return Err("value has leading or trailing spaces".to_string());
    }
    if value.chars().count() > MAX_VALUE_LEN {
        return Err(format!("value is longer than {MAX_VALUE_LEN} characters"));
    }
    if value.chars().any(char::is_control) {
        return Err("value has a control character".to_string());
    }
    Ok(())
}

/// The `--tags` argument: JSON, built by serde so a quote or comma in the
/// value cannot break out of it (the CLI's shorthand ends values at commas).
pub fn tags_json(key: &str, value: &str) -> String {
    serde_json::json!([{ "Key": key, "Value": value }]).to_string()
}

/// Whether `instance` already holds exactly `value` for `key` (nothing to do).
pub fn already_set(instance: &Instance, key: &str, value: &str) -> bool {
    instance.tags.get(key).is_some_and(|v| v == value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inst(id: &str, state: &str, env: Option<&str>, app: Option<&str>, name: &str) -> Instance {
        let mut i = Instance::new(id.to_string(), state.to_string());
        i.env = env.map(str::to_string);
        i.name = Some(name.to_string());
        if let Some(a) = app {
            i.tags.insert(APP_TAG.to_string(), a.to_string());
        }
        i
    }

    fn fleet() -> Vec<Instance> {
        vec![
            inst("i-00000001", "running", Some("DEV1"), Some("cassandra"), "c1"),
            inst("i-00000002", "stopped", Some("dev1"), Some("cassandra"), "c2"),
            inst("i-00000003", "running", Some("DEV2"), Some("cassandra"), "c3"),
            inst("i-00000004", "running", Some("DEV1"), Some("kafka"), "k1"),
            inst("i-00000005", "terminated", Some("DEV1"), Some("kafka"), "k2"),
        ]
    }

    fn ids(v: Vec<&Instance>) -> Vec<&str> {
        v.into_iter().map(|i| i.instance_id.as_str()).collect()
    }

    #[test]
    fn an_unaimed_scope_targets_nothing() {
        let s = Scope { running: true, stopped: true, ..Default::default() };
        assert!(matches(&fleet(), &s).is_empty());
    }

    #[test]
    fn environment_and_application_narrow_together_ignoring_case() {
        let f = fleet();
        let s = Scope {
            env: Some("Dev1".into()),
            app: Some("CASSANDRA".into()),
            running: true,
            stopped: true,
        };
        assert_eq!(ids(matches(&f, &s)), ["i-00000001", "i-00000002"]);
    }

    #[test]
    fn the_state_boxes_choose_running_and_or_stopped_and_never_terminated() {
        let f = fleet();
        let mut s = Scope { env: Some("DEV1".into()), running: true, ..Default::default() };
        assert_eq!(ids(matches(&f, &s)), ["i-00000001", "i-00000004"]);
        s.running = false;
        s.stopped = true;
        assert_eq!(ids(matches(&f, &s)), ["i-00000002"]);
        s.running = false;
        s.stopped = false;
        assert!(matches(&f, &s).is_empty());
    }

    #[test]
    fn dropdown_lists_are_distinct_and_sorted() {
        let f = fleet();
        assert_eq!(environments(&f), ["DEV1", "DEV2"]);
        assert_eq!(applications(&f, Some("dev2")), ["cassandra"]);
        assert_eq!(applications(&f, None), ["cassandra", "kafka"]);
    }

    #[test]
    fn reserved_keys_are_not_offered_or_accepted() {
        let mut i = inst("i-00000001", "running", None, None, "x");
        i.tags.insert("aws:autoscaling:groupName".into(), "g".into());
        i.tags.insert("Owner".into(), "me".into());
        assert_eq!(tag_keys(&[i]), ["Owner"]);
        assert!(check_key("AWS:foo").is_err());
        assert!(check_key("Owner").is_ok());
        assert!(check_key(" Owner").is_err());
        assert!(check_key("").is_err());
    }

    #[test]
    fn values_are_checked_and_json_survives_hostile_text() {
        assert!(check_value("").is_err());
        assert!(check_value("  ").is_err());
        assert!(check_value("a\nb").is_err());
        assert!(check_value(&"x".repeat(257)).is_err());
        assert!(check_value("prod one").is_ok());
        let j = tags_json("K", "a\",\"Key\":\"b");
        let v: serde_json::Value = serde_json::from_str(&j).unwrap();
        assert_eq!(v.as_array().unwrap().len(), 1);
        assert_eq!(v[0]["Value"], "a\",\"Key\":\"b");
    }

    #[test]
    fn already_set_means_exact_match() {
        let mut i = inst("i-00000001", "running", None, None, "x");
        i.tags.insert("Owner".into(), "me".into());
        assert!(already_set(&i, "Owner", "me"));
        assert!(!already_set(&i, "Owner", "Me"));
        assert!(!already_set(&i, "Other", "me"));
    }
}
