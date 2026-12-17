//! Environment selection for the Scripts dialogs.
//!
//! Several AWS accounts host more than one environment, told apart by the
//! `MMODAL_ENV` tag on each instance. The Scripts dialogs therefore select an
//! *environment* rather than an *account*, and narrow their bastion dropdowns
//! to instances carrying that tag value.
//!
//! The list shown in the dropdown is the **union** of the environments declared
//! for the account in `accounts.json` (which is where a `vault_addr` can be
//! attached) and the environments actually discovered in the account's loaded
//! inventory. That way a new environment becomes selectable as soon as its
//! instances appear, and declaring it is only needed to give it a Vault
//! address.
//!
//! This module is deliberately free of `egui` and of the inventory types so it
//! can be unit tested directly.

use crate::accounts::AccountEnvironment;

/// One selectable row in a Scripts dialog's Environment dropdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptEnv {
    pub account_id: String,
    pub account_label: String,
    /// The `MMODAL_ENV` tag value this row targets. Empty means the account
    /// has no environment dimension at all (nothing declared, no tagged
    /// instances) — the pre-existing whole-account behavior.
    pub env: String,
    /// Text shown in the dropdown: the environment name on its own. Accounts
    /// with no environment dimension show their account label instead, since
    /// there is nothing else to name them by.
    pub label: String,
}

impl ScriptEnv {
    /// Stable identity for a row, used to match the current selection and to
    /// key the cached bastion pair.
    pub fn key(&self) -> (String, String) {
        (self.account_id.clone(), self.env.clone())
    }
}

/// Environment names are typed by hand in both `accounts.json` and the AWS tag,
/// so they are compared case-insensitively and trimmed.
pub fn env_eq(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// The environment a file name appears to belong to, if it names one.
///
/// A PEM is usually saved as `<user>-<ENV>.pem`, so the name says which
/// environment the key was made for. `names` are the environments the app
/// knows; one is "named" when it appears in `file_name` as a whole token --
/// bounded by anything that is not a letter or digit -- so `DEV1` is not read
/// out of `DEV10` and `prod` is not read out of `product`. Case-insensitive.
/// The longest name wins, for the same reason (`DEV1` inside `DEV1-EAST`).
pub fn env_named_in(file_name: &str, names: &[String]) -> Option<String> {
    let hay = file_name.to_ascii_lowercase();
    let bytes = hay.as_bytes();
    let mut best: Option<&String> = None;
    for name in names {
        let needle = name.trim().to_ascii_lowercase();
        if needle.is_empty() || best.is_some_and(|b| b.trim().len() >= needle.len()) {
            continue;
        }
        let mut from = 0;
        while let Some(rel) = hay[from..].find(&needle) {
            let start = from + rel;
            let end = start + needle.len();
            let before_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
            let after_ok = end >= bytes.len() || !bytes[end].is_ascii_alphanumeric();
            if before_ok && after_ok {
                best = Some(name);
                break;
            }
            from = start + 1;
        }
    }
    best.cloned()
}

/// Whether an instance carrying `tag` belongs to environment `env`.
///
/// An empty `env` matches everything: that is the untagged-account case, where
/// no environment filter should be applied at all.
pub fn env_matches(tag: Option<&str>, env: &str) -> bool {
    if env.trim().is_empty() {
        return true;
    }
    tag.is_some_and(|t| env_eq(t, env))
}

/// Build the Environment dropdown rows for one account.
///
/// `declared` comes from `accounts.json`, `discovered` from the `MMODAL_ENV`
/// tags in that account's inventory (duplicates are fine — they are collapsed
/// here). Declared environments keep their declaration order and their declared
/// spelling; extra discovered ones follow, sorted alphabetically.
///
/// `hidden` is the toolbar's **Exclude Env** selection: those environments are
/// dropped from the list, so the Scripts dialogs offer the same environments
/// the Inventory page is showing. An account whose environments are *all*
/// excluded contributes no rows at all — it does **not** fall back to the
/// unfiltered whole-account row, which would quietly re-expose every bastion
/// the user just hid.
/// The environment names an account's instances name, decided **per
/// account**: when any instance carries a non-empty value under one of the
/// `primary` keys (`MMODAL_ENV` and its spellings), only those values count;
/// only when none does is the `fallback` list (`Env` / `Environment`) read.
///
/// Per account rather than per instance, so one stray `Environment=shared` on
/// a box in an `MMODAL_ENV`-tagged account does not add an environment of its
/// own. Values come back trimmed and in instance order, duplicates and all —
/// [`build`] dedupes case-insensitively.
pub fn discovered_envs<'a>(
    tag_sets: impl Iterator<Item = &'a std::collections::BTreeMap<String, String>> + Clone,
    primary: &[String],
    fallback: &[String],
) -> Vec<String> {
    let read = |keys: &[String]| -> Vec<String> {
        tag_sets
            .clone()
            .filter_map(|tags| {
                keys.iter()
                    .filter_map(|k| tags.get(k))
                    .map(|v| v.trim())
                    .find(|v| !v.is_empty())
                    .map(str::to_string)
            })
            .collect()
    };
    let from_primary = read(primary);
    if from_primary.is_empty() {
        read(fallback)
    } else {
        from_primary
    }
}

/// Environments named by the account's **bastions** — the instances the
/// configured `primary_bastion_filter` / `secondary_bastion_filter` match (case-
/// insensitive substring of the id or name). This is what lets a new
/// environment appear in an account that declares others: if it has a bastion,
/// the Scripts dialogs can use it, so it is offered without being declared.
///
/// A blank filter matches **nothing** here (it means "show everything" for the
/// dropdowns, and reading it that way would discover every environment from
/// every instance, which is the stray-tag problem a declared list exists to
/// stop). Tag precedence is the same per-account rule as [`discovered_envs`].
pub fn bastion_envs<'a>(
    rows: impl Iterator<Item = (&'a str, &'a str, &'a std::collections::BTreeMap<String, String>)>,
    filters: &[&str],
    primary: &[String],
    fallback: &[String],
) -> Vec<String> {
    let needles: Vec<String> = filters
        .iter()
        .map(|f| f.trim().to_ascii_lowercase())
        .filter(|f| !f.is_empty())
        .collect();
    let matched: Vec<&std::collections::BTreeMap<String, String>> = rows
        .filter(|(id, name, _)| {
            let id = id.to_ascii_lowercase();
            let name = name.to_ascii_lowercase();
            needles.iter().any(|n| id.contains(n) || name.contains(n))
        })
        .map(|(_, _, tags)| tags)
        .collect();
    discovered_envs(matched.into_iter(), primary, fallback)
}

/// The **excluded** environments that have a bastion: the subset of `hidden`
/// (the Exclude Env selection, lowercase) that [`bastion_envs`] finds. Those
/// are environments the Scripts dialogs could use but the user has switched
/// off, which is worth saying once rather than leaving silent. Returned
/// lowercase, sorted, deduped.
pub fn excluded_bastion_envs<'a>(
    rows: impl Iterator<Item = (&'a str, &'a str, &'a std::collections::BTreeMap<String, String>)>,
    filters: &[&str],
    primary: &[String],
    fallback: &[String],
    hidden: &std::collections::HashSet<String>,
) -> Vec<String> {
    let mut out: Vec<String> = bastion_envs(rows, filters, primary, fallback)
        .into_iter()
        .map(|e| e.to_ascii_lowercase())
        .filter(|e| hidden.iter().any(|h| h.trim().eq_ignore_ascii_case(e)))
        .collect();
    out.sort();
    out.dedup();
    out
}

pub fn build(
    account_id: &str,
    account_label: &str,
    declared: &[AccountEnvironment],
    discovered: &[String],
    hidden: &[String],
) -> Vec<ScriptEnv> {
    let mut names: Vec<String> = Vec::new();
    let push_unique = |name: &str, names: &mut Vec<String>| {
        let name = name.trim();
        if name.is_empty() || names.iter().any(|n| env_eq(n, name)) {
            return;
        }
        names.push(name.to_string());
    };

    for env in declared {
        push_unique(&env.name, &mut names);
    }

    // Discovered names are appended in a stable alphabetical order rather than
    // inventory order, which depends on how AWS happened to return the page.
    let mut extra: Vec<&str> = discovered.iter().map(|s| s.trim()).collect();
    extra.sort_by_key(|s| s.to_ascii_lowercase());
    for name in extra {
        push_unique(name, &mut names);
    }

    // No environment dimension: one row for the account itself. Bastion
    // dropdowns then apply no environment filter, exactly as before. There is
    // no environment name here, so Exclude Env has nothing to act on.
    if names.is_empty() {
        return vec![ScriptEnv {
            account_id: account_id.to_string(),
            account_label: account_label.to_string(),
            env: String::new(),
            label: account_label.to_string(),
        }];
    }

    names
        .into_iter()
        .filter(|env| !hidden.iter().any(|h| env_eq(h, env)))
        .map(|env| ScriptEnv {
            account_id: account_id.to_string(),
            account_label: account_label.to_string(),
            label: env.clone(),
            env,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn keys(k: &[&str]) -> Vec<String> {
        k.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn mmodal_env_anywhere_in_the_account_hides_the_fallback_tags() {
        let sets = [
            tags(&[("MMODAL_ENV", "dev1")]),
            tags(&[("Environment", "shared")]),
            tags(&[("MMODAL_ENV", "  "), ("Env", "prod")]),
        ];
        let got = discovered_envs(
            sets.iter(),
            &keys(&["MMODAL_ENV", "mmodal_env"]),
            &keys(&["Env", "Environment"]),
        );
        assert_eq!(got, vec!["dev1".to_string()]);
    }

    #[test]
    fn with_no_usable_mmodal_env_the_fallback_tags_are_read() {
        let sets = [
            tags(&[("MMODAL_ENV", "")]),
            tags(&[("Environment", "shared")]),
            tags(&[("Env", "prod")]),
            tags(&[("Unrelated", "x")]),
        ];
        let got = discovered_envs(
            sets.iter(),
            &keys(&["MMODAL_ENV", "mmodal_env"]),
            &keys(&["Env", "Environment"]),
        );
        assert_eq!(got, vec!["shared".to_string(), "prod".to_string()]);
        assert!(discovered_envs([].iter(), &keys(&["MMODAL_ENV"]), &keys(&["Env"])).is_empty());
    }

    #[test]
    fn a_bastion_names_its_environment_even_in_a_declared_account() {
        let bastion = tags(&[("MMODAL_ENV", "NewEnv")]);
        let web = tags(&[("MMODAL_ENV", "stray")]);
        let rows = [
            ("i-1", "newenv-bastion-1", &bastion),
            ("i-2", "web-1", &web),
        ];
        let got = bastion_envs(
            rows.iter().map(|(a, b, c)| (*a, *b, *c)),
            &["bastion", "bastion"],
            &keys(&["MMODAL_ENV"]),
            &keys(&["Env"]),
        );
        assert_eq!(got, vec!["NewEnv".to_string()], "non-bastions add nothing");
    }

    #[test]
    fn a_blank_bastion_filter_discovers_nothing() {
        let t = tags(&[("MMODAL_ENV", "x")]);
        let rows = [("i-1", "bastion", &t)];
        let got = bastion_envs(
            rows.iter().map(|(a, b, c)| (*a, *b, *c)),
            &["", "  "],
            &keys(&["MMODAL_ENV"]),
            &[],
        );
        assert!(got.is_empty());
    }

    #[test]
    fn only_excluded_environments_with_a_bastion_are_reported() {
        let a = tags(&[("MMODAL_ENV", "DEV3")]);
        let b = tags(&[("MMODAL_ENV", "dev4")]);
        let c = tags(&[("MMODAL_ENV", "dev5")]);
        let rows = [
            ("i-1", "dev3-bastion", &a),
            ("i-2", "dev4-bastion", &b),
            ("i-3", "dev5-web", &c),
        ];
        let hidden: std::collections::HashSet<String> =
            ["dev3".to_string(), "dev5".to_string()].into_iter().collect();
        let got = excluded_bastion_envs(
            rows.iter().map(|(x, y, z)| (*x, *y, *z)),
            &["bastion"],
            &keys(&["MMODAL_ENV"]),
            &[],
            &hidden,
        );
        assert_eq!(got, vec!["dev3".to_string()]);
    }

    fn declared(names: &[&str]) -> Vec<AccountEnvironment> {
        names
            .iter()
            .map(|n| AccountEnvironment {
                name: (*n).to_string(),
                vault_addr: None,
                domain: None,
            })
            .collect()
    }

    fn owned(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_string()).collect()
    }

    /// Nothing excluded — the common case.
    fn rows(
        account_id: &str,
        label: &str,
        decl: &[AccountEnvironment],
        disc: &[String],
    ) -> Vec<ScriptEnv> {
        build(account_id, label, decl, disc, &[])
    }

    #[test]
    fn declared_and_discovered_are_unioned() {
        let r = rows("111", "Dev", &declared(&["DEV1"]), &owned(&["DEV2"]));
        assert_eq!(r.iter().map(|r| r.env.as_str()).collect::<Vec<_>>(), ["DEV1", "DEV2"]);
    }

    #[test]
    fn declared_spelling_wins_over_discovered() {
        // accounts.json says "DEV1"; the tag says "dev1". One row, declared
        // casing, so the label matches what the admin wrote.
        let r = rows("111", "Dev", &declared(&["DEV1"]), &owned(&["dev1"]));
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].env, "DEV1");
    }

    #[test]
    fn declared_order_is_preserved_and_discovered_are_sorted() {
        let r = rows(
            "111",
            "Dev",
            &declared(&["ZONE-B", "ZONE-A"]),
            &owned(&["zeta", "alpha"]),
        );
        assert_eq!(
            r.iter().map(|r| r.env.as_str()).collect::<Vec<_>>(),
            ["ZONE-B", "ZONE-A", "alpha", "zeta"]
        );
    }

    #[test]
    fn duplicate_discovered_values_collapse() {
        // Every instance carries the tag, so the raw list is full of repeats.
        let r = rows("111", "Dev", &[], &owned(&["DEV1", "DEV1", "DEV2", "DEV1"]));
        assert_eq!(r.iter().map(|r| r.env.as_str()).collect::<Vec<_>>(), ["DEV1", "DEV2"]);
    }

    #[test]
    fn rows_are_labelled_with_the_environment_alone() {
        // No "Account — ENV" prefix: the environment name is the label.
        let r = rows("111", "Dev", &declared(&["DEV1", "DEV2"]), &[]);
        assert_eq!(r[0].label, "DEV1");
        assert_eq!(r[1].label, "DEV2");
        assert_eq!(r[0].account_label, "Dev", "the account is still tracked");
    }

    #[test]
    fn a_single_environment_is_labelled_with_its_own_name() {
        let r = rows("222", "Prod", &declared(&["PROD"]), &[]);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].label, "PROD");
        assert_eq!(r[0].env, "PROD");
    }

    #[test]
    fn untagged_account_falls_back_to_the_account_label() {
        // Nothing declared, nothing tagged: there is no environment name to
        // show, so the account name is the only thing left to call it.
        let r = rows("333", "Legacy", &[], &[]);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].label, "Legacy");
        assert_eq!(r[0].env, "", "an empty env means no environment filter");
    }

    #[test]
    fn blank_names_are_ignored_on_both_sides() {
        let r = rows("111", "Dev", &declared(&["  ", ""]), &owned(&["", "   "]));
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].env, "", "all names were blank — treat as untagged");
    }

    #[test]
    fn names_are_trimmed() {
        let r = rows("111", "Dev", &[], &owned(&["  DEV1  "]));
        assert_eq!(r[0].env, "DEV1");
    }

    #[test]
    fn excluded_environments_are_dropped() {
        // "Exclude Env" in the toolbar hid DEV2.
        let r = build(
            "111",
            "Dev",
            &declared(&["DEV1", "DEV2"]),
            &[],
            &owned(&["dev2"]),
        );
        assert_eq!(r.iter().map(|r| r.env.as_str()).collect::<Vec<_>>(), ["DEV1"]);
    }

    #[test]
    fn exclusion_matches_case_insensitively() {
        // hidden_envs stores lowercase; accounts.json declares upper.
        let r = build("111", "Dev", &declared(&["DEV1"]), &[], &owned(&["  dev1 "]));
        assert!(r.is_empty());
    }

    #[test]
    fn an_account_with_every_environment_excluded_contributes_nothing() {
        // It must NOT collapse to an unfiltered whole-account row, which would
        // re-expose the bastions the user just hid.
        let r = build(
            "111",
            "Dev",
            &declared(&["DEV1", "DEV2"]),
            &[],
            &owned(&["DEV1", "DEV2"]),
        );
        assert!(r.is_empty(), "the account drops out of the dropdown entirely");
    }

    #[test]
    fn exclusion_applies_to_discovered_environments_too() {
        let r = build("111", "Dev", &[], &owned(&["DEV1", "DEV2"]), &owned(&["dev1"]));
        assert_eq!(r.iter().map(|r| r.env.as_str()).collect::<Vec<_>>(), ["DEV2"]);
    }

    #[test]
    fn an_untagged_account_is_unaffected_by_exclusions() {
        // It has no environment name for Exclude Env to match against.
        let r = build("333", "Legacy", &[], &[], &owned(&["dev1", "legacy"]));
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].label, "Legacy");
    }

    #[test]
    fn env_matches_is_case_insensitive_and_trimmed() {
        assert!(env_matches(Some("DEV1"), "dev1"));
        assert!(env_matches(Some(" dev1 "), "DEV1"));
        assert!(!env_matches(Some("DEV2"), "DEV1"));
    }

    #[test]
    fn empty_env_matches_everything_including_untagged() {
        assert!(env_matches(Some("DEV1"), ""));
        assert!(env_matches(None, ""));
        assert!(env_matches(None, "   "));
    }

    #[test]
    fn untagged_instance_never_matches_a_named_environment() {
        // Otherwise an untagged box would show up under every environment and
        // a script could be aimed at it by accident.
        assert!(!env_matches(None, "DEV1"));
    }

    #[test]
    fn key_pairs_account_and_environment() {
        let r = rows("111", "Dev", &declared(&["DEV1", "DEV2"]), &[]);
        assert_eq!(r[0].key(), ("111".to_string(), "DEV1".to_string()));
        assert_ne!(r[0].key(), r[1].key());
    }
}
