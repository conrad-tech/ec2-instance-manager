use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use crate::accounts;
use crate::error::Result;
use crate::models::{
    Mode, PersonalScript, PortForwardPreset, ProfileConfig, RecentConnection, SavedFilter,
    TagMapping, UserEnvironment,
};
use crate::util::{home_dir, split_csv};

const APP_DIR: &str = "ec2-manager";
const FILE_NAME: &str = "config.ini";
const RECENTS_LIMIT: usize = 20;

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub default_mode: Mode,
    pub default_terminal: Option<String>,
    pub default_region: Option<String>,
    pub account_regions: BTreeMap<String, String>,
    pub tag_mapping: TagMapping,
    pub favorites: BTreeMap<String, Vec<String>>,
    /// Favourited resources, keyed by resource kind (`targetgroup`,
    /// `loadbalancer`, `asg`, `bucket`, `hostedzone`).
    ///
    /// **Separate from `favorites`, which is instances.** That one is keyed by
    /// `account:region` because an instance id is only unique inside one, and
    /// the EC2 "Show Favorites" filter reads it by scope. Every id in here is
    /// already globally unique — an ARN carries its own account, a bucket name
    /// is unique across all of AWS, a hosted zone id is unique — so a scope
    /// would be a key with nothing to disambiguate. Mixing the two would also
    /// put resource ids in front of the instance filter, which matches nothing
    /// and is a question nobody should have to ask.
    pub resource_favorites: BTreeMap<String, Vec<String>>,
    pub recents: Vec<RecentConnection>,
    pub saved_filters: BTreeMap<String, Vec<SavedFilter>>,
    pub port_forward_presets: Vec<PortForwardPreset>,
    pub profiles: Vec<ProfileConfig>,
    /// Environments the user declared through Manage Accounts, unioned with
    /// the ones `accounts.json` declares. Repeated-key list form, since one
    /// account has several.
    pub user_environments: Vec<UserEnvironment>,
    pub last_selected_profile: Option<String>,
    pub theme: Option<String>,
    /// Accent colour key (`style::Accent::key`); absent means the default.
    pub accent: Option<String>,
    pub scroll_sensitivity: Option<f32>,
    pub ui_scale: Option<f32>,
    pub account_colors_enabled: bool,
    pub account_colors: BTreeMap<String, String>,
    /// Display order per account, keyed by `profile_id`. Written by Manage
    /// Accounts and layered over `accounts.json`'s own `sort_order` during
    /// the merge, so a bundled account can be moved without editing the
    /// asset. Absent means "wherever the bundled list put it".
    pub profile_orders: BTreeMap<String, u32>,
    /// The instance tag key that names an environment, per account.
    ///
    /// `MMODAL_ENV` is this organisation's convention, but an account outside
    /// the usual set may tag under `Environment`, `env`, or anything else --
    /// and until this existed such an account showed **no** environments at
    /// all, silently. Absent means fall through to the global `env_keys` list
    /// and then `MMODAL_ENV`, which is exactly today's behaviour.
    pub profile_env_tags: BTreeMap<String, String>,
    pub reset_filter_on_profile_switch: bool,
    /// Environment names excluded from the color legend
    pub excluded_envs: Vec<String>,
    /// Account ids the user chose never to be prompted about again.
    ///
    /// Persisted rather than held in memory because "never ask again" that
    /// forgets on restart is not never. This is the only store discovery needs
    /// beyond the profile list itself: *added* means the id is in `profiles`,
    /// *dismissed* means it is here, and anything else is new.
    pub accounts_dismissed: Vec<String>,
    /// Account ids whose region search has already run.
    ///
    /// An account with genuinely zero instances looks exactly like an account
    /// pointed at the wrong region -- an empty `describe-instances` either
    /// way -- so the sweep can never conclude "nothing here, stop asking" from
    /// its own result. Without this record it would re-run a full
    /// seventeen-region sweep on every launch, forever, for an account that is
    /// simply empty. Recorded whether or not a region was found: `None` is an
    /// answer.
    pub region_searched: Vec<String>,
    /// Whether the one-shot "shared excluded by default" migration has run.
    pub shared_env_default_applied: bool,
    /// Saved window position/size from last close
    pub window_x: Option<f32>,
    pub window_y: Option<f32>,
    pub window_w: Option<f32>,
    pub window_h: Option<f32>,
    pub window_maximized: Option<bool>,
    /// Starting path used when opening the remote SSM file browser in a
    /// new connection tab. Falls back to "/home/ec2-user" if unset.
    pub default_remote_browser_path: Option<String>,
    /// Starting path for the remote file browser on a bastion (an instance
    /// matching the features.json primary/secondary bastion filter).
    /// `{{user}}` expands to the SSH login saved for the environment. Unset
    /// means the VS Code rule: `/efs/home/<login>`, or `/home/ec2-user`
    /// for the built-in login (also the result when no login is saved).
    pub default_bastion_browser_path: Option<String>,
    /// Starting directory used by the native Upload/Download file dialogs.
    /// Falls back to the OS default (typically last-used) if unset.
    pub default_local_dialog_path: Option<String>,
    /// Global library of known SSH private-key (pem) paths the user has
    /// added or that were discovered while scanning ~/.ssh/config.
    pub ssh_pem_library: Vec<String>,
    /// Per-profile default pem path (profile_id -> pem path).
    /// What each Jira ticket looked like when it was last opened, keyed by
    /// ticket key. Drives the unread badge; see `jira::unread_keys`.
    pub jira_seen: BTreeMap<String, crate::jira::SeenRecord>,
    /// Whether the seen store has ever been populated.
    ///
    /// Without this the first launch marks **every** ticket unread, because
    /// none has a record — technically true and completely useless. The first
    /// poll baselines instead, and only then does an unrecorded ticket mean
    /// "new to you".
    pub jira_seen_baselined: bool,
    pub ssh_pem_default: BTreeMap<String, String>,
    /// Per-profile SSH login user (profile_id -> user, e.g. "ec2-user").
    pub ssh_user_default: BTreeMap<String, String>,
    /// Per-instance pem override (instance_id -> pem path). Takes
    /// precedence over the profile default for that one instance.
    pub ssh_pem_instance: BTreeMap<String, String>,
    /// Per-profile "don't ask for pem again" flag (profile_id -> true).
    pub vscode_pem_suppressed: BTreeMap<String, bool>,
    /// Hosts file the port-forward resolver reads, if the user pointed it
    /// somewhere other than the machine's own. Read-only, always — see
    /// `crate::forwards`.
    pub forwards_hosts_file: Option<String>,
    /// The person login (`firstname.lastname`) the Fix Missing Agent Info
    /// dialog was last asked to remember for its bastion logins. Preferred
    /// over every other source by [`AppConfig::person_login`].
    pub ansible_login: Option<String>,
    /// Turns off the syntax colours and indent guides the terminal adds
    /// to a file shown with vim / nano / cat. Off-switch so the default
    /// (colours on) needs no stored key.
    pub terminal_syntax_off: bool,
    /// Port forwards the user unticked, keyed like the other VS Code
    /// settings (`vscode_key`) with the DNS names as the value.
    ///
    /// Stores the *disabled* names rather than the enabled ones, so a
    /// forward added to forwards.json later shows up switched on instead of
    /// being silently absent because it was missing from a list saved
    /// months ago.
    pub disabled_forwards: BTreeMap<String, Vec<String>>,
    /// Forwards the user added from the Port Forwards window, keyed like
    /// `disabled_forwards`. Layered over `forwards.json` at runtime, which
    /// stays the shared baseline.
    pub user_forwards: BTreeMap<String, Vec<crate::forwards::ForwardEntry>>,
    /// Environments where the background port-forward tunnel was switched
    /// off, keyed like the other VS Code settings. Stores the *off* set
    /// because the option ships on.
    pub tunnel_off: BTreeMap<String, bool>,
    /// Tunnel failures the user has cleared, keyed the same way, with the
    /// exact reason that was cleared as the value.
    ///
    /// Storing the *reason* rather than a flag is what makes this safe: an
    /// account someone has permanently lost stops shouting, but a different
    /// failure later still does. Clearing never stops the retry, so access
    /// coming back still brings the tunnel up on its own.
    pub tunnel_dismissed: BTreeMap<String, String>,
    /// Last primary/secondary bastion pair selected in the create-user
    /// script dialog, keyed by environment/profile_id. Value is
    /// "primary_instance_id|secondary_instance_id" (either side may be
    /// empty). Used to pre-fill the dialog on the next run.
    pub bastion_selections: BTreeMap<String, String>,
    /// Last Cassandra cert run per `<account>.<ENV>`, one JSON line each.
    pub cassandra_runs: BTreeMap<String, String>,
    /// Pending Cassandra restart per `<account>.<ENV>`, one JSON line each.
    pub cassandra_schedules: BTreeMap<String, String>,
    /// User-authored scripts shown under the built-in entries in the
    /// Scripts menu ("Add Script"). Order is the menu order.
    pub personal_scripts: Vec<PersonalScript>,
    /// User-defined alert watchers (the Alerts window's Add/Update alert).
    pub custom_alerts: Vec<crate::custom_alerts::CustomAlert>,
    /// Cached git personal access token, exported as `GIT_PAT` by Prep
    /// Terminal. Stored base64-encoded in config.ini — that is obfuscation,
    /// not encryption: anyone who can read the file can read the token.
    pub git_pat: Option<String>,
    /// Last file-browser path the user navigated to, keyed by instance id.
    /// Re-opening that instance starts the browser here instead of the
    /// default. Only set once the listing for the path succeeds.
    pub file_browser_paths: BTreeMap<String, String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            default_mode: Mode::Live,
            default_terminal: None,
            default_region: Some("us-east-1".to_string()),
            account_regions: BTreeMap::new(),
            tag_mapping: TagMapping::default(),
            favorites: BTreeMap::new(),
            resource_favorites: BTreeMap::new(),
            recents: Vec::new(),
            saved_filters: BTreeMap::new(),
            port_forward_presets: vec![
                PortForwardPreset {
                    name: "ssh-local".to_string(),
                    local_port: 2222,
                    remote_port: 22,
                },
                PortForwardPreset {
                    name: "postgres".to_string(),
                    local_port: 5432,
                    remote_port: 5432,
                },
            ],
            profiles: Vec::new(),
            user_environments: Vec::new(),
            last_selected_profile: None,
            theme: None,
            accent: None,
            scroll_sensitivity: None,
            ui_scale: None,
            account_colors_enabled: true,
            account_colors: BTreeMap::new(),
            profile_orders: BTreeMap::new(),
            profile_env_tags: BTreeMap::new(),
            reset_filter_on_profile_switch: true,
            excluded_envs: Vec::new(),
            accounts_dismissed: Vec::new(),
            region_searched: Vec::new(),
            shared_env_default_applied: false,
            window_x: None,
            window_y: None,
            window_w: None,
            window_h: None,
            window_maximized: None,
            default_remote_browser_path: None,
            default_bastion_browser_path: None,
            default_local_dialog_path: None,
            ssh_pem_library: Vec::new(),
            jira_seen: BTreeMap::new(),
            jira_seen_baselined: false,
            ssh_pem_default: BTreeMap::new(),
            ssh_user_default: BTreeMap::new(),
            ssh_pem_instance: BTreeMap::new(),
            vscode_pem_suppressed: BTreeMap::new(),
            forwards_hosts_file: None,
            ansible_login: None,
            terminal_syntax_off: false,
            disabled_forwards: BTreeMap::new(),
            user_forwards: BTreeMap::new(),
            tunnel_off: BTreeMap::new(),
            tunnel_dismissed: BTreeMap::new(),
            bastion_selections: BTreeMap::new(),
            cassandra_runs: BTreeMap::new(),
            cassandra_schedules: BTreeMap::new(),
            personal_scripts: Vec::new(),
            custom_alerts: Vec::new(),
            git_pat: None,
            file_browser_paths: BTreeMap::new(),
        }
    }
}

impl AppConfig {
    pub fn config_path() -> Option<PathBuf> {
        if cfg!(windows) {
            std::env::var_os("APPDATA")
                .map(PathBuf::from)
                .map(|p| p.join(APP_DIR).join(FILE_NAME))
                .or_else(|| {
                    home_dir().map(|p| {
                        p.join("AppData")
                            .join("Roaming")
                            .join(APP_DIR)
                            .join(FILE_NAME)
                    })
                })
        } else {
            home_dir().map(|p| p.join(".config").join(APP_DIR).join(FILE_NAME))
        }
    }

    pub fn load() -> Result<Self> {
        let Some(path) = Self::config_path() else {
            let mut cfg = Self::default();
            cfg.apply_bundled_accounts();
            return Ok(cfg);
        };

        if !path.exists() {
            let mut cfg = Self::default();
            cfg.apply_bundled_accounts();
            return Ok(cfg);
        }

        let raw = fs::read_to_string(path)?;
        let mut cfg = Self::parse(&raw);
        cfg.apply_bundled_accounts();

        Ok(cfg)
    }

    /// Union the compiled-in `accounts.json` list with whatever `parse` read
    /// out of `config.ini`.
    ///
    /// This used to be `cfg.profiles = accounts::load_accounts()`, which read
    /// the user's own `profile_name.*` entries and then discarded them three
    /// lines later -- so an account added by hand disappeared at the next
    /// launch. See `accounts::merge_profiles` for which side wins what.
    fn apply_bundled_accounts(&mut self) {
        let bundled = accounts::load_accounts();
        self.profiles = accounts::merge_profiles(
            bundled,
            &self.profiles.clone(),
            &self.profile_orders,
        );
    }

    pub fn save(&self) -> Result<()> {
        let Some(path) = Self::config_path() else {
            return Ok(());
        };

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        fs::write(path, self.to_text())?;
        Ok(())
    }

    /// The tag keys to try, in order, when reading an instance's environment
    /// in this account.
    ///
    /// The order is **the account's own key, then `MMODAL_ENV` (and its
    /// lower-case spelling), then the global `env_keys` list** -- and the
    /// last two are that way round on purpose:
    ///
    /// - `MMODAL_ENV` is what this application is actually built around.
    ///   `accounts.json`, `bastion_key`, `vscode_key` and `script_env` all key
    ///   on it. Putting anything ahead of it silently re-resolves the
    ///   environment of every instance that already worked -- and a real EC2
    ///   instance routinely carries a generic `Env` tag *alongside*
    ///   `MMODAL_ENV`, so "ahead of it" is not a corner case. `sim.rs` sets
    ///   both on every simulated instance, which is where this was caught.
    /// - The lower-case `mmodal_env` is a real spelling in this tree (sim
    ///   writes it, and the GUI's own lookups carried an `or_else` for it
    ///   before this function existed). It belongs in the chain, never as a
    ///   second bypassing lookup at a call site.
    /// - `env_keys` is therefore **last resort**. It is the vestigial mapping
    ///   nothing consumed until now; last is the only place it can sit without
    ///   demoting live behaviour, and it still earns its place there, because
    ///   an account tagging only `Env` now resolves where it never did before.
    ///
    /// Do not "tidy" `env_keys` back up the list.
    ///
    /// Deduped, so a configured key already in the chain is not probed twice;
    /// blanks dropped, since a blank key would match a blank tag name.
    /// The environment tag keys split into the two tiers the dropdowns use:
    /// `(primary, fallback)`. Primary is the account's own key, `MMODAL_ENV`
    /// and its lower-case spelling; fallback is the global `Env` /
    /// `Environment` list, minus anything already primary. See
    /// `script_env::discovered_envs` for how an account chooses between them.
    pub fn env_tag_tiers_for(&self, account_id: &str) -> (Vec<String>, Vec<String>) {
        let mut primary: Vec<String> = Vec::new();
        let mut push = |list: &mut Vec<String>, k: &str| {
            let k = k.trim();
            if !k.is_empty() && !list.iter().any(|e| e == k) {
                list.push(k.to_string());
            }
        };
        if let Some(own) = self.profile_env_tags.get(account_id) {
            push(&mut primary, own);
        }
        push(&mut primary, "MMODAL_ENV");
        push(&mut primary, "mmodal_env");
        let mut fallback: Vec<String> = Vec::new();
        for k in &self.tag_mapping.env_keys {
            if !primary.iter().any(|p| p == k.trim()) {
                push(&mut fallback, k);
            }
        }
        (primary, fallback)
    }

    pub fn env_tag_keys_for(&self, account_id: &str) -> Vec<String> {
        let mut keys: Vec<String> = Vec::new();
        let mut push = |k: &str| {
            let k = k.trim();
            if !k.is_empty() && !keys.iter().any(|e| e == k) {
                keys.push(k.to_string());
            }
        };
        if let Some(own) = self.profile_env_tags.get(account_id) {
            push(own);
        }
        push("MMODAL_ENV");
        push("mmodal_env");
        for k in &self.tag_mapping.env_keys {
            push(k);
        }
        keys
    }

    pub fn upsert_account_region(&mut self, account_id: &str, region: &str) {
        if !account_id.is_empty() && !region.is_empty() {
            self.account_regions
                .insert(account_id.to_string(), region.to_string());
        }
    }

    /// Add a pem path to the global library if not already present.
    pub fn add_pem_to_library(&mut self, pem: &str) {
        let pem = pem.trim();
        if !pem.is_empty() && !self.ssh_pem_library.iter().any(|p| p == pem) {
            self.ssh_pem_library.push(pem.to_string());
        }
    }

    /// The pem library ordered for display: alphabetical by filename
    /// (case-insensitive), with the full path as a tiebreak so two keys of
    /// the same name in different directories keep a stable order. Storage
    /// order is left alone; only the dropdowns care.
    pub fn sorted_pem_library(&self) -> Vec<String> {
        let mut pems = self.ssh_pem_library.clone();
        pems.sort_by_cached_key(|p| {
            let name = std::path::Path::new(p)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| p.clone());
            (name.to_lowercase(), p.to_lowercase())
        });
        pems
    }

    /// Key under which the VS Code pem, SSH login and prompt-suppression
    /// settings are cached.
    ///
    /// One account may host several environments (`MMODAL_ENV`), each with
    /// its own keys and its own logins, so the key carries both — the same
    /// shape as `bastion_key`. An empty `env` (an instance with no
    /// `MMODAL_ENV` tag) collapses to the bare profile id, which is also
    /// the key older builds wrote.
    ///
    /// The tag is free text, so the environment is upper-cased: `dev1` and
    /// `DEV1` are one environment everywhere else in the app and must not
    /// become two cache entries here.
    pub fn vscode_key(profile_id: &str, env: &str) -> String {
        let env = env.trim();
        if env.is_empty() {
            profile_id.to_string()
        } else {
            format!("{profile_id}.{}", env.to_uppercase())
        }
    }

    /// Resolve the pem to use for a given instance: per-instance override
    /// first, then the environment default, then the account-wide one.
    /// Returns None if none is set.
    pub fn resolve_pem(
        &self,
        profile_id: &str,
        env: &str,
        instance_id: &str,
    ) -> Option<String> {
        self.ssh_pem_instance
            .get(instance_id)
            .or_else(|| self.ssh_pem_default.get(&Self::vscode_key(profile_id, env)))
            .or_else(|| self.ssh_pem_default.get(profile_id))
            .cloned()
    }

    /// Resolve the SSH login user for an environment, falling back to the
    /// account-wide value and then to "ec2-user".
    pub fn resolve_ssh_user(&self, profile_id: &str, env: &str) -> String {
        self.ssh_user_default
            .get(&Self::vscode_key(profile_id, env))
            .or_else(|| self.ssh_user_default.get(profile_id))
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| "ec2-user".to_string())
    }

    /// The login for an environment's bastion when it is a person's own
    /// (`firstname.lastname`), for runs that log in to a bastion as the
    /// person rather than as `ec2-user`.
    ///
    /// Tried in order: the login the person asked to be remembered
    /// ([`Self::ansible_login`]), this environment's saved login, the account's, then the
    /// most common person login saved anywhere (ties go to the alphabetically
    /// first), because a person is the same person in every environment and an
    /// environment nobody has configured yet should not fall back to
    /// `ec2-user` while its neighbour shows their name. A saved `ec2-user` is
    /// never returned: it is the instances' own account, not a person's.
    pub fn person_login(&self, profile_id: &str, env: &str) -> Option<String> {
        fn person(u: &str) -> Option<String> {
            let u = u.trim();
            (u.contains('.')
                && u.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
            .then(|| u.to_string())
        }
        self.ansible_login
            .as_deref()
            .and_then(person)
            .or_else(|| {
                self.ssh_user_default
                    .get(&Self::vscode_key(profile_id, env))
                    .and_then(|u| person(u))
            })
            .or_else(|| self.ssh_user_default.get(profile_id).and_then(|u| person(u)))
            .or_else(|| {
                let mut counts: BTreeMap<String, usize> = BTreeMap::new();
                for u in self.ssh_user_default.values().filter_map(|u| person(u)) {
                    *counts.entry(u).or_default() += 1;
                }
                counts
                    .into_iter()
                    .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
                    .map(|(u, _)| u)
            })
    }

    /// The pem saved for **this environment only** — no per-instance
    /// override, no account-wide fallback.
    ///
    /// [`Self::resolve_pem`] layers instance → environment → account, which
    /// is right for Open in VS Code: an account with one environment sets a
    /// key once in Settings and every box inherits it. It is wrong for an
    /// account hosting several environments, where inheriting means an
    /// environment nobody has configured quietly connects with another
    /// environment's key — and reports success while doing it.
    pub fn env_pem(&self, profile_id: &str, env: &str) -> Option<String> {
        self.ssh_pem_default
            .get(&Self::vscode_key(profile_id, env))
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
    }

    /// The login saved for **this environment only**, falling back to
    /// `ec2-user` but never to the account-wide entry.
    ///
    /// `ec2-user` is a real default — the AMI's own account — rather than
    /// another environment's answer, so inheriting *it* is safe in a way that
    /// inheriting a sibling environment's login is not.
    pub fn env_ssh_user(&self, profile_id: &str, env: &str) -> String {
        self.ssh_user_default
            .get(&Self::vscode_key(profile_id, env))
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| "ec2-user".to_string())
    }

    /// Whether "don't ask again" was ticked for this environment.
    ///
    /// Deliberately does *not* fall back to the account-wide entry when the
    /// instance carries an environment: opting out for one environment must
    /// not silently opt out of every other one, whose key and login are
    /// usually different. An untagged instance keys on the bare profile id,
    /// so an opt-out saved by an older build still applies there.
    pub fn vscode_prompt_suppressed(&self, profile_id: &str, env: &str) -> bool {
        self.vscode_pem_suppressed
            .get(&Self::vscode_key(profile_id, env))
            .copied()
            .unwrap_or(false)
    }

    /// Remember the pem and login chosen for an environment.
    pub fn set_vscode_defaults(
        &mut self,
        profile_id: &str,
        env: &str,
        pem: &str,
        user: &str,
    ) {
        let key = Self::vscode_key(profile_id, env);
        self.ssh_pem_default.insert(key.clone(), pem.to_string());
        self.ssh_user_default.insert(key, user.to_string());
    }

    /// Save the bastions, login user and key chosen in the Port Forwards
    /// window's Login dialog.
    ///
    /// Deliberately writes the keys the rest of the app already reads rather
    /// than a private set: the pem and user are what Open in VS Code
    /// resolves, and the bastions are the pair the Scripts dialogs share. One
    /// place to fix a terminated bastion is the point.
    ///
    /// An empty `secondary` is stored as empty rather than refused — plenty
    /// of environments have one box, and the Scripts dialogs already accept
    /// a half-filled pair.
    pub fn set_port_forward_login(
        &mut self,
        account_id: &str,
        env: &str,
        primary: &str,
        secondary: &str,
        user: &str,
        pem: &str,
    ) {
        self.set_vscode_defaults(account_id, env, pem, user);
        self.add_pem_to_library(pem);
        self.set_bastion_selection(account_id, env, primary, secondary);
    }

    /// Record the "don't ask again" opt-out for one environment.
    pub fn suppress_vscode_prompt(&mut self, profile_id: &str, env: &str) {
        self.vscode_pem_suppressed
            .insert(Self::vscode_key(profile_id, env), true);
    }

    /// Hosts file the port-forward resolver reads: the user's override, or
    /// the machine's own. Only ever read — see `crate::forwards`.
    pub fn hosts_file_path(&self) -> String {
        self.forwards_hosts_file
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .unwrap_or_else(crate::forwards::default_hosts_path)
    }

    /// Whether the background port-forward tunnel runs for this
    /// environment. On unless the user switched it off.
    pub fn tunnel_enabled(&self, profile_id: &str, env: &str) -> bool {
        !self
            .tunnel_off
            .get(&Self::vscode_key(profile_id, env))
            .copied()
            .unwrap_or(false)
    }

    /// Switch the background tunnel on or off for an environment.
    pub fn set_tunnel_enabled(&mut self, profile_id: &str, env: &str, enabled: bool) {
        let key = Self::vscode_key(profile_id, env);
        if enabled {
            self.tunnel_off.remove(&key);
        } else {
            self.tunnel_off.insert(key, true);
        }
    }

    /// Whether `reason` is the failure the user already cleared for this
    /// environment. A *different* failure is never silenced.
    pub fn tunnel_error_dismissed(
        &self,
        profile_id: &str,
        env: &str,
        reason: &str,
    ) -> bool {
        self.tunnel_dismissed
            .get(&Self::vscode_key(profile_id, env))
            .map(|d| d == reason.trim())
            .unwrap_or(false)
    }

    /// Silence this exact failure for this environment. Retries continue —
    /// clearing hides the noise, it does not switch the tunnel off.
    pub fn dismiss_tunnel_error(&mut self, profile_id: &str, env: &str, reason: &str) {
        let reason = reason.trim();
        if reason.is_empty() {
            return;
        }
        self.tunnel_dismissed
            .insert(Self::vscode_key(profile_id, env), reason.to_string());
    }

    /// Forget any cleared failure, so the next one speaks up. Called when a
    /// tunnel comes up.
    pub fn clear_tunnel_dismissal(&mut self, profile_id: &str, env: &str) -> bool {
        self.tunnel_dismissed
            .remove(&Self::vscode_key(profile_id, env))
            .is_some()
    }

    /// Whether the user unticked this forward for this environment.
    pub fn forward_disabled(&self, profile_id: &str, env: &str, host: &str) -> bool {
        self.disabled_forwards
            .get(&Self::vscode_key(profile_id, env))
            .map(|names| names.iter().any(|n| n.eq_ignore_ascii_case(host.trim())))
            .unwrap_or(false)
    }

    /// Forwards the user added for this environment.
    pub fn user_forwards_for(&self, profile_id: &str, env: &str) -> &[crate::forwards::ForwardEntry] {
        self.user_forwards
            .get(&Self::vscode_key(profile_id, env))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Add a forward for an environment. A host already added there is
    /// replaced rather than duplicated.
    pub fn add_user_forward(
        &mut self,
        profile_id: &str,
        env: &str,
        entry: crate::forwards::ForwardEntry,
    ) {
        let list = self
            .user_forwards
            .entry(Self::vscode_key(profile_id, env))
            .or_default();
        list.retain(|e| !e.host.eq_ignore_ascii_case(&entry.host));
        list.push(entry);
    }

    /// Remove a forward the user added. Returns whether one was there.
    pub fn remove_user_forward(&mut self, profile_id: &str, env: &str, host: &str) -> bool {
        let key = Self::vscode_key(profile_id, env);
        let Some(list) = self.user_forwards.get_mut(&key) else {
            return false;
        };
        let before = list.len();
        list.retain(|e| !e.host.eq_ignore_ascii_case(host.trim()));
        let removed = list.len() != before;
        if list.is_empty() {
            self.user_forwards.remove(&key);
        }
        removed
    }

    /// Tick or untick a forward for an environment.
    pub fn set_forward_disabled(
        &mut self,
        profile_id: &str,
        env: &str,
        host: &str,
        disabled: bool,
    ) {
        let key = Self::vscode_key(profile_id, env);
        let host = host.trim();
        if host.is_empty() {
            return;
        }
        let names = self.disabled_forwards.entry(key.clone()).or_default();
        if disabled {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(host)) {
                names.push(host.to_string());
            }
        } else {
            names.retain(|n| !n.eq_ignore_ascii_case(host));
        }
        if names.is_empty() {
            self.disabled_forwards.remove(&key);
        }
    }

    /// Drop the opt-out for an account and every environment under it, so
    /// the pem prompt comes back. Returns true if anything was cleared.
    pub fn clear_vscode_prompt_suppression(&mut self, profile_id: &str) -> bool {
        let prefix = format!("{profile_id}.");
        let before = self.vscode_pem_suppressed.len();
        self.vscode_pem_suppressed
            .retain(|key, _| key != profile_id && !key.starts_with(&prefix));
        before != self.vscode_pem_suppressed.len()
    }

    /// Key under which a bastion pair is cached.
    ///
    /// One account may host several environments (`MMODAL_ENV`), each with its
    /// own bastions, so the key carries both. An empty `env` — an account with
    /// no environment dimension — collapses to the bare account id, which is
    /// also the key older builds wrote, so those accounts keep exactly one
    /// entry across the upgrade.
    ///
    /// The environment is **upper-cased**, for the same reason
    /// [`Self::vscode_key`] upper-cases it: the tag is free text, and `dev1`
    /// and `DEV1` are one environment everywhere else in the app. Without
    /// this an account whose instances are tagged inconsistently gets one pem
    /// entry but two bastion entries. Builds before this wrote the tag's own
    /// casing, which [`Self::bastion_key_legacy`] still reads.
    fn bastion_key(account_id: &str, env: &str) -> String {
        let env = env.trim();
        if env.is_empty() {
            account_id.to_string()
        } else {
            format!("{account_id}.{}", env.to_uppercase())
        }
    }

    /// The pre-upper-casing spelling of [`Self::bastion_key`], read so an
    /// existing selection survives the change rather than needing re-picking.
    fn bastion_key_legacy(account_id: &str, env: &str) -> String {
        let env = env.trim();
        if env.is_empty() {
            account_id.to_string()
        } else {
            format!("{account_id}.{env}")
        }
    }

    /// Last (primary, secondary) bastion instance ids selected for the Scripts
    /// dialogs in the given account/environment. All three scripts share this.
    ///
    /// Falls back to the account-level entry written by builds that predate
    /// per-environment selection, so an existing saved pair is offered as the
    /// starting value the first time a newly-split account is opened.
    pub fn bastion_selection(&self, account_id: &str, env: &str) -> Option<(String, String)> {
        self.env_bastion_selection(account_id, env).or_else(|| {
            Self::split_bastion_pair(self.bastion_selections.get(account_id)?)
        })
    }

    /// The pair saved for **this environment only**, with no fall back to the
    /// account-wide entry.
    ///
    /// An account hosting several environments has one bastion pair per
    /// environment, so inheriting the account entry means whichever
    /// environment was configured first silently becomes the default for the
    /// rest — and a dialog prefilled that way is one careless Save from
    /// writing the wrong boxes as this environment's own. The Port Forwards
    /// window uses this; the Scripts dialogs keep the inheriting
    /// [`Self::bastion_selection`], whose fallback is what carries a
    /// pre-per-environment selection forward.
    pub fn env_bastion_selection(
        &self,
        account_id: &str,
        env: &str,
    ) -> Option<(String, String)> {
        let raw = self
            .bastion_selections
            .get(&Self::bastion_key(account_id, env))
            .or_else(|| {
                self.bastion_selections
                    .get(&Self::bastion_key_legacy(account_id, env))
            })?;
        Self::split_bastion_pair(raw)
    }

    fn split_bastion_pair(raw: &str) -> Option<(String, String)> {
        let mut parts = raw.splitn(2, '|');
        let primary = parts.next().unwrap_or("").to_string();
        let secondary = parts.next().unwrap_or("").to_string();
        Some((primary, secondary))
    }

    /// Remember the primary/secondary bastion pair for an account/environment.
    pub fn set_bastion_selection(
        &mut self,
        account_id: &str,
        env: &str,
        primary: &str,
        secondary: &str,
    ) {
        self.bastion_selections.insert(
            Self::bastion_key(account_id, env),
            format!("{primary}|{secondary}"),
        );
    }

    fn cassandra_run_key(account_id: &str, env: &str) -> String {
        format!("{}.{}", account_id.trim(), env.trim().to_ascii_uppercase())
    }

    pub fn cassandra_last_run(&self, account_id: &str, env: &str) -> Option<crate::cassandra_cert::LastRun> {
        self.cassandra_runs
            .get(&Self::cassandra_run_key(account_id, env))
            .and_then(|l| crate::cassandra_cert::LastRun::from_line(l))
    }

    pub fn set_cassandra_last_run(&mut self, account_id: &str, env: &str, run: &crate::cassandra_cert::LastRun) {
        self.cassandra_runs
            .insert(Self::cassandra_run_key(account_id, env), run.to_line());
    }

    pub fn cassandra_schedule(&self, account_id: &str, env: &str) -> Option<crate::cassandra_cert::ScheduleRecord> {
        self.cassandra_schedules
            .get(&Self::cassandra_run_key(account_id, env))
            .and_then(|l| crate::cassandra_cert::ScheduleRecord::from_line(l))
    }

    pub fn set_cassandra_schedule(&mut self, account_id: &str, env: &str, rec: &crate::cassandra_cert::ScheduleRecord) {
        self.cassandra_schedules
            .insert(Self::cassandra_run_key(account_id, env), rec.to_line());
    }

    pub fn clear_cassandra_schedule(&mut self, account_id: &str, env: &str) {
        self.cassandra_schedules.remove(&Self::cassandra_run_key(account_id, env));
    }

    /// Every pending schedule as `(account_id, ENV, record)`. The key is
    /// `<account>.<ENV>`; an account id carries no dot.
    pub fn all_cassandra_schedules(&self) -> Vec<(String, String, crate::cassandra_cert::ScheduleRecord)> {
        self.cassandra_schedules
            .iter()
            .filter_map(|(k, v)| {
                let (account, env) = k.split_once('.')?;
                let rec = crate::cassandra_cert::ScheduleRecord::from_line(v)?;
                Some((account.to_string(), env.to_string(), rec))
            })
            .collect()
    }

    /// The remembered file-browser path for an instance, if the user has
    /// navigated there before.
    pub fn file_browser_path(&self, instance_id: &str) -> Option<String> {
        self.file_browser_paths
            .get(instance_id)
            .filter(|p| !p.trim().is_empty())
            .cloned()
    }

    /// Remember the file-browser path for an instance. A no-op when either
    /// side is blank, so a stray empty value never displaces the default.
    pub fn set_file_browser_path(&mut self, instance_id: &str, path: &str) {
        let instance_id = instance_id.trim();
        let path = path.trim();
        if instance_id.is_empty() || path.is_empty() {
            return;
        }
        self.file_browser_paths
            .insert(instance_id.to_string(), path.to_string());
    }

    pub fn scope_key(account_id: &str, region: &str) -> String {
        format!("{}:{}", account_id.trim(), region.trim())
    }

    pub fn favorites_for_scope(&self, account_id: &str, region: &str) -> Vec<String> {
        let key = Self::scope_key(account_id, region);
        self.favorites.get(&key).cloned().unwrap_or_default()
    }

    pub fn is_favorite(&self, account_id: &str, region: &str, instance_id: &str) -> bool {
        let key = Self::scope_key(account_id, region);
        self.favorites
            .get(&key)
            .map(|v| v.iter().any(|id| id.eq_ignore_ascii_case(instance_id)))
            .unwrap_or(false)
    }


    pub fn toggle_favorite(&mut self, account_id: &str, region: &str, instance_id: &str) -> bool {
        let key = Self::scope_key(account_id, region);
        let entry = self.favorites.entry(key).or_default();
        if let Some(idx) = entry
            .iter()
            .position(|id| id.eq_ignore_ascii_case(instance_id))
        {
            entry.remove(idx);
            false
        } else {
            entry.push(instance_id.to_string());
            entry.sort();
            true
        }
    }

    /// Is this resource favorited?
    ///
    /// `kind` is `ResourceKind::as_str` — the same stable fragment the cache
    /// keys use, not the sub-tab's label, so renaming a tab cannot silently
    /// orphan somebody's favorites.
    pub fn is_resource_favorite(&self, kind: &str, id: &str) -> bool {
        self.resource_favorites
            .get(kind)
            .map(|v| v.iter().any(|held| held == id))
            .unwrap_or(false)
    }

    /// Toggle it, returning whether it is now favorited.
    ///
    /// Compared **case-sensitively**, unlike the instance one. An instance id
    /// is hex and case-insensitive in practice; these are ARNs and bucket
    /// names, where case is significant — S3 allows `Alpha-Assets` and
    /// `alpha-assets` to be two different buckets, and folding them would let
    /// starring one un-star the other.
    pub fn toggle_resource_favorite(&mut self, kind: &str, id: &str) -> bool {
        let entry = self.resource_favorites.entry(kind.to_string()).or_default();
        if let Some(idx) = entry.iter().position(|held| held == id) {
            entry.remove(idx);
            false
        } else {
            entry.push(id.to_string());
            entry.sort();
            true
        }
    }

    /// Every favorited id for one kind.
    pub fn resource_favorites_for(&self, kind: &str) -> Vec<String> {
        self.resource_favorites.get(kind).cloned().unwrap_or_default()
    }

    pub fn add_recent_connection(&mut self, recent: RecentConnection) {
        self.recents.retain(|item| {
            !(item.account_id == recent.account_id
                && item.region == recent.region
                && item.instance_id.eq_ignore_ascii_case(&recent.instance_id))
        });
        self.recents.insert(0, recent);
        if self.recents.len() > RECENTS_LIMIT {
            self.recents.truncate(RECENTS_LIMIT);
        }
    }

    pub fn recents_for_scope(&self, account_id: &str, region: &str) -> Vec<RecentConnection> {
        self.recents
            .iter()
            .filter(|item| item.account_id == account_id && item.region == region)
            .cloned()
            .collect()
    }

    pub fn saved_filters_for_scope(&self, account_id: &str, region: &str) -> Vec<SavedFilter> {
        let key = Self::scope_key(account_id, region);
        self.saved_filters.get(&key).cloned().unwrap_or_default()
    }

    pub fn upsert_saved_filter(&mut self, account_id: &str, region: &str, saved: SavedFilter) {
        let key = Self::scope_key(account_id, region);
        let list = self.saved_filters.entry(key).or_default();

        if let Some(existing) = list
            .iter_mut()
            .find(|item| item.name.eq_ignore_ascii_case(&saved.name))
        {
            *existing = saved;
            return;
        }

        list.push(saved);
        list.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });
    }

    pub fn delete_saved_filter(&mut self, account_id: &str, region: &str, name: &str) -> bool {
        let key = Self::scope_key(account_id, region);
        let Some(list) = self.saved_filters.get_mut(&key) else {
            return false;
        };

        let before = list.len();
        list.retain(|item| !item.name.eq_ignore_ascii_case(name));
        before != list.len()
    }

    pub fn upsert_port_forward_preset(&mut self, preset: PortForwardPreset) {
        if let Some(existing) = self
            .port_forward_presets
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(&preset.name))
        {
            *existing = preset;
            return;
        }

        self.port_forward_presets.push(preset);
        self.port_forward_presets.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });
    }

    pub fn delete_port_forward_preset(&mut self, name: &str) -> bool {
        let before = self.port_forward_presets.len();
        self.port_forward_presets
            .retain(|preset| !preset.name.eq_ignore_ascii_case(name));
        before != self.port_forward_presets.len()
    }

    pub fn has_configured_profiles(&self) -> bool {
        !self.profiles.is_empty()
    }

    fn parse(raw: &str) -> Self {
        let mut cfg = Self::default();
        cfg.recents.clear();

        let mut profile_names: BTreeMap<String, String> = BTreeMap::new();
        let mut profile_regions: BTreeMap<String, String> = BTreeMap::new();
        let mut profile_account_ids: BTreeMap<String, String> = BTreeMap::new();

        for line in raw.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            let Some((k, v)) = line.split_once('=') else {
                continue;
            };

            let key = k.trim();
            let value = v.trim();

            if let Some(rest) = key.strip_prefix("profile_name.") {
                if !rest.is_empty() && !value.is_empty() {
                    profile_names.insert(rest.to_string(), value.to_string());
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("profile_region.") {
                if !rest.is_empty() && !value.is_empty() {
                    profile_regions.insert(rest.to_string(), value.to_string());
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("profile_account_id.") {
                if !rest.is_empty() && !value.is_empty() {
                    profile_account_ids.insert(rest.to_string(), value.to_string());
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("account_color.") {
                if !rest.is_empty() && !value.is_empty() {
                    cfg.account_colors
                        .insert(rest.to_string(), value.to_string());
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("profile_order.") {
                if !rest.is_empty() {
                    if let Ok(order) = value.parse::<u32>() {
                        cfg.profile_orders.insert(rest.to_string(), order);
                    }
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("profile_env_tag.") {
                if !rest.is_empty() && !value.is_empty() {
                    cfg.profile_env_tags
                        .insert(rest.to_string(), value.to_string());
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("account_region.") {
                if !rest.is_empty() && !value.is_empty() {
                    cfg.account_regions
                        .insert(rest.to_string(), value.to_string());
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("ssh_pem.") {
                if !rest.is_empty() && !value.is_empty() {
                    cfg.ssh_pem_default
                        .insert(rest.to_string(), value.to_string());
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("ssh_user.") {
                if !rest.is_empty() && !value.is_empty() {
                    cfg.ssh_user_default
                        .insert(rest.to_string(), value.to_string());
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("ssh_pem_instance.") {
                if !rest.is_empty() && !value.is_empty() {
                    cfg.ssh_pem_instance
                        .insert(rest.to_string(), value.to_string());
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("bastion_pair.") {
                if !rest.is_empty() && !value.is_empty() {
                    cfg.bastion_selections
                        .insert(rest.to_string(), value.to_string());
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("cassandra_schedule.") {
                if !rest.is_empty() && !value.is_empty() {
                    cfg.cassandra_schedules.insert(rest.to_string(), value.to_string());
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("cassandra_run.") {
                if !rest.is_empty() && !value.is_empty() {
                    cfg.cassandra_runs.insert(rest.to_string(), value.to_string());
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("fb_path.") {
                if !rest.is_empty() && !value.is_empty() {
                    cfg.file_browser_paths
                        .insert(rest.to_string(), value.to_string());
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("forward_dismissed.") {
                if !rest.is_empty() && !value.is_empty() {
                    cfg.tunnel_dismissed
                        .insert(rest.to_string(), value.to_string());
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("forward_ports_off.") {
                if !rest.is_empty() && value == "1" {
                    cfg.tunnel_off.insert(rest.to_string(), true);
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("jira_seen.") {
                // `<updated>|<b64 status>`. The status is encoded for the
                // reason personal_script's fields are: this file is line-based
                // and a status name is free text.
                if !rest.is_empty() {
                    if let Some((updated, status)) = value.split_once('|') {
                        cfg.jira_seen.insert(
                            rest.to_string(),
                            crate::jira::SeenRecord {
                                updated: updated.trim().to_string(),
                                status: decode_b64(status).unwrap_or_default(),
                            },
                        );
                    }
                }
                continue;
            }

            if key == "jira_seen_baselined" {
                cfg.jira_seen_baselined = value == "1";
                continue;
            }

            if let Some(rest) = key.strip_prefix("user_forward.") {
                // host|ip|port — validated on entry, so none can hold a `|`.
                let mut parts = value.split('|');
                let host = parts.next().unwrap_or("").trim();
                let ip = parts.next().unwrap_or("").trim();
                let port = parts.next().and_then(|p| p.trim().parse::<u16>().ok());
                if !rest.is_empty() && !host.is_empty() && !ip.is_empty() {
                    cfg.user_forwards
                        .entry(rest.to_string())
                        .or_default()
                        .push(crate::forwards::ForwardEntry {
                            ip: ip.to_string(),
                            host: host.to_string(),
                            port,
                        });
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("forwards_disabled.") {
                if !rest.is_empty() {
                    let names: Vec<String> = value
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    if !names.is_empty() {
                        cfg.disabled_forwards.insert(rest.to_string(), names);
                    }
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("vscode_pem_suppress.") {
                if !rest.is_empty() {
                    cfg.vscode_pem_suppressed.insert(
                        rest.to_string(),
                        matches!(value, "1" | "true" | "TRUE"),
                    );
                }
                continue;
            }

            // Checked BEFORE `favorite.`, which is a prefix of it — the
            // other way round, every `resource_favorite.asg=` line would be
            // read as an instance favorite in an account called
            // `resource_favorite.asg`.
            if let Some(rest) = key.strip_prefix("resource_favorite.") {
                if !rest.is_empty() {
                    cfg.resource_favorites
                        .insert(rest.to_string(), split_csv(value));
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("favorite.") {
                if !rest.is_empty() {
                    cfg.favorites.insert(rest.to_string(), split_csv(value));
                }
                continue;
            }

            if let Some(rest) = key.strip_prefix("saved_filter.") {
                if rest.is_empty() || value.is_empty() {
                    continue;
                }
                if let Some(saved) = parse_saved_filter(value) {
                    cfg.saved_filters
                        .entry(rest.to_string())
                        .or_default()
                        .push(saved);
                }
                continue;
            }

            match key {
                "default_mode" => {
                    if let Some(parsed) = Mode::parse(value) {
                        cfg.default_mode = parsed;
                    }
                }
                "default_terminal" => {
                    cfg.default_terminal = if value.is_empty() {
                        None
                    } else {
                        Some(value.to_string())
                    };
                }
                "default_region" => {
                    cfg.default_region = if value.is_empty() {
                        None
                    } else {
                        Some(value.to_string())
                    };
                }
                "env_keys" => {
                    let parsed = split_csv(value);
                    if !parsed.is_empty() {
                        cfg.tag_mapping.env_keys = parsed;
                    }
                }
                "app_keys" => {
                    let parsed = split_csv(value);
                    if !parsed.is_empty() {
                        cfg.tag_mapping.app_keys = parsed;
                    }
                }
                "role_keys" => {
                    let parsed = split_csv(value);
                    if !parsed.is_empty() {
                        cfg.tag_mapping.role_keys = parsed;
                    }
                }
                "team_keys" => {
                    let parsed = split_csv(value);
                    if !parsed.is_empty() {
                        cfg.tag_mapping.team_keys = parsed;
                    }
                }
                "recent" => {
                    if let Some(recent) = parse_recent(value) {
                        cfg.recents.push(recent);
                    }
                }
                "port_forward_preset" => {
                    if let Some(preset) = parse_port_forward_preset(value) {
                        cfg.upsert_port_forward_preset(preset);
                    }
                }
                "personal_script" => {
                    if let Some(script) = parse_personal_script(value) {
                        cfg.personal_scripts.push(script);
                    }
                }
                "custom_alert" => {
                    if let Some(alert) = parse_custom_alert(value) {
                        cfg.custom_alerts.push(alert);
                    }
                }
                "account_env" => {
                    if let Some(env) = parse_account_env(value) {
                        cfg.user_environments.push(env);
                    }
                }
                "git_pat" => {
                    cfg.git_pat = decode_b64(value).filter(|t| !t.is_empty());
                }
                "theme" => {
                    cfg.theme = if value.is_empty() {
                        None
                    } else {
                        Some(value.to_string())
                    };
                }
                "accent" => {
                    cfg.accent = if value.is_empty() {
                        None
                    } else {
                        Some(value.to_string())
                    };
                }
                "scroll_sensitivity" => {
                    if let Ok(val) = value.parse::<f32>() {
                        cfg.scroll_sensitivity = Some(val);
                    }
                }
                "ui_scale" => {
                    if let Ok(val) = value.parse::<f32>() {
                        cfg.ui_scale = Some(val);
                    }
                }
                "account_colors_enabled" => {
                    cfg.account_colors_enabled = !matches!(value, "0" | "false" | "FALSE");
                }
                "reset_filter_on_profile_switch" => {
                    cfg.reset_filter_on_profile_switch = !matches!(value, "0" | "false" | "FALSE");
                }
                "excluded_envs" => {
                    cfg.excluded_envs = split_csv(value);
                }
                "accounts_dismissed" => {
                    cfg.accounts_dismissed = split_csv(value);
                }
                "region_searched" => {
                    cfg.region_searched = split_csv(value);
                }
                "shared_env_default_applied" => {
                    cfg.shared_env_default_applied = matches!(value, "1" | "true" | "TRUE");
                }
                "last_selected_profile" => {
                    cfg.last_selected_profile = if value.is_empty() {
                        None
                    } else {
                        Some(value.to_string())
                    };
                }
                "window_x" => { if let Ok(v) = value.parse::<f32>() { cfg.window_x = Some(v); } }
                "window_y" => { if let Ok(v) = value.parse::<f32>() { cfg.window_y = Some(v); } }
                "window_w" => { if let Ok(v) = value.parse::<f32>() { cfg.window_w = Some(v); } }
                "window_h" => { if let Ok(v) = value.parse::<f32>() { cfg.window_h = Some(v); } }
                "window_maximized" => { cfg.window_maximized = Some(matches!(value, "1" | "true" | "TRUE")); }
                "ssh_pem_known" => {
                    if !value.is_empty() && !cfg.ssh_pem_library.iter().any(|p| p == value) {
                        cfg.ssh_pem_library.push(value.to_string());
                    }
                }
                "default_remote_browser_path" => {
                    cfg.default_remote_browser_path = if value.is_empty() {
                        None
                    } else {
                        Some(value.to_string())
                    };
                }
                "default_bastion_browser_path" => {
                    cfg.default_bastion_browser_path = if value.is_empty() {
                        None
                    } else {
                        Some(value.to_string())
                    };
                }
                "default_local_dialog_path" => {
                    cfg.default_local_dialog_path = if value.is_empty() {
                        None
                    } else {
                        Some(value.to_string())
                    };
                }
                "terminal_syntax_off" => {
                    cfg.terminal_syntax_off = value == "1";
                }
                "ansible_login" => {
                    cfg.ansible_login = Some(value.trim().to_string()).filter(|u| !u.is_empty());
                }
                "forwards_hosts_file" => {
                    cfg.forwards_hosts_file = if value.is_empty() {
                        None
                    } else {
                        Some(value.to_string())
                    };
                }
                _ => {}
            }
        }

        // Merge profile_name and profile_region maps into Vec<ProfileConfig>.
        for (id, display_name) in &profile_names {
            cfg.profiles.push(ProfileConfig {
                profile_id: id.clone(),
                display_name: display_name.clone(),
                account_id: profile_account_ids.get(id).cloned().unwrap_or_default(),
                region: profile_regions.get(id).cloned(),
                sort_order: None,
                color: None,
            });
        }

        cfg
    }

    fn to_text(&self) -> String {
        let mut lines = vec![
            format!("default_mode={}", self.default_mode.as_str()),
            format!(
                "default_terminal={}",
                self.default_terminal.clone().unwrap_or_default()
            ),
            format!(
                "default_region={}",
                self.default_region.clone().unwrap_or_default()
            ),
            format!("env_keys={}", self.tag_mapping.env_keys.join(",")),
            format!("app_keys={}", self.tag_mapping.app_keys.join(",")),
            format!("role_keys={}", self.tag_mapping.role_keys.join(",")),
            format!("team_keys={}", self.tag_mapping.team_keys.join(",")),
        ];

        if let Some(theme) = &self.theme {
            lines.push(format!("theme={theme}"));
        }
        if let Some(accent) = &self.accent {
            lines.push(format!("accent={accent}"));
        }

        if let Some(val) = self.scroll_sensitivity {
            lines.push(format!("scroll_sensitivity={val}"));
        }

        if let Some(val) = self.ui_scale {
            lines.push(format!("ui_scale={val}"));
        }

        if let Some(v) = self.window_x { lines.push(format!("window_x={v}")); }
        if let Some(v) = self.window_y { lines.push(format!("window_y={v}")); }
        if let Some(v) = self.window_w { lines.push(format!("window_w={v}")); }
        if let Some(v) = self.window_h { lines.push(format!("window_h={v}")); }
        if let Some(v) = self.window_maximized { lines.push(format!("window_maximized={}", if v { "true" } else { "false" })); }

        if let Some(ref p) = self.default_remote_browser_path {
            lines.push(format!("default_remote_browser_path={p}"));
        }
        if let Some(ref p) = self.default_bastion_browser_path {
            lines.push(format!("default_bastion_browser_path={p}"));
        }
        if let Some(ref p) = self.default_local_dialog_path {
            lines.push(format!("default_local_dialog_path={p}"));
        }

        for pem in &self.ssh_pem_library {
            lines.push(format!("ssh_pem_known={pem}"));
        }
        for (profile, pem) in &self.ssh_pem_default {
            lines.push(format!("ssh_pem.{profile}={pem}"));
        }
        for (profile, user) in &self.ssh_user_default {
            lines.push(format!("ssh_user.{profile}={user}"));
        }
        for (instance, pem) in &self.ssh_pem_instance {
            lines.push(format!("ssh_pem_instance.{instance}={pem}"));
        }
        for (env, pair) in &self.bastion_selections {
            lines.push(format!("bastion_pair.{env}={pair}"));
        }
        for (env, run) in &self.cassandra_runs {
            lines.push(format!("cassandra_run.{env}={run}"));
        }
        for (env, rec) in &self.cassandra_schedules {
            lines.push(format!("cassandra_schedule.{env}={rec}"));
        }
        if self.terminal_syntax_off {
            lines.push("terminal_syntax_off=1".to_string());
        }
        if let Some(ref p) = self.forwards_hosts_file {
            lines.push(format!("forwards_hosts_file={p}"));
        }
        if let Some(u) = self.ansible_login.as_deref().filter(|u| !u.is_empty()) {
            lines.push(format!("ansible_login={u}"));
        }
        for (key, reason) in &self.tunnel_dismissed {
            if !reason.is_empty() {
                lines.push(format!("forward_dismissed.{key}={reason}"));
            }
        }
        for (key, off) in &self.tunnel_off {
            if *off {
                lines.push(format!("forward_ports_off.{key}=1"));
            }
        }
        for (ticket, rec) in &self.jira_seen {
            lines.push(format!(
                "jira_seen.{ticket}={}|{}",
                rec.updated,
                encode_b64(&rec.status)
            ));
        }
        if self.jira_seen_baselined {
            lines.push("jira_seen_baselined=1".to_string());
        }
        for (key, names) in &self.disabled_forwards {
            if !names.is_empty() {
                lines.push(format!("forwards_disabled.{key}={}", names.join(",")));
            }
        }
        for (key, entries) in &self.user_forwards {
            for e in entries {
                lines.push(format!(
                    "user_forward.{key}={}|{}|{}",
                    e.host,
                    e.ip,
                    e.port.map(|p| p.to_string()).unwrap_or_default()
                ));
            }
        }
        for (profile, suppressed) in &self.vscode_pem_suppressed {
            if *suppressed {
                lines.push(format!("vscode_pem_suppress.{profile}=1"));
            }
        }

        // Only the user's own accounts. A bundled account written here would
        // be read back by `merge_profiles` and kept even after it was dropped
        // from `assets/accounts.json` -- resurrecting a retired account
        // permanently, under its last-known label, where it shows in every
        // dropdown and fails with credential errors that read as an auth
        // problem. Skipping them also keeps a plaintext inventory of our AWS
        // accounts out of `config.ini`, which is the same thing
        // `accounts::remove_stale_accounts_file` exists to defend.
        let bundled_ids: Vec<String> = accounts::load_accounts()
            .into_iter()
            .map(|p| p.profile_id)
            .collect();
        for profile in self
            .profiles
            .iter()
            .filter(|p| !bundled_ids.contains(&p.profile_id))
        {
            lines.push(format!(
                "profile_name.{}={}",
                profile.profile_id, profile.display_name
            ));
            if !profile.account_id.is_empty() {
                lines.push(format!(
                    "profile_account_id.{}={}",
                    profile.profile_id, profile.account_id
                ));
            }
            if let Some(region) = &profile.region {
                lines.push(format!(
                    "profile_region.{}={}",
                    profile.profile_id, region
                ));
            }
        }

        if let Some(last) = &self.last_selected_profile {
            lines.push(format!("last_selected_profile={last}"));
        }

        if !self.account_colors_enabled {
            lines.push("account_colors_enabled=0".to_string());
        }

        if !self.reset_filter_on_profile_switch {
            lines.push("reset_filter_on_profile_switch=0".to_string());
        }

        if !self.excluded_envs.is_empty() {
            lines.push(format!("excluded_envs={}", self.excluded_envs.join(",")));
        }

        if !self.accounts_dismissed.is_empty() {
            lines.push(format!(
                "accounts_dismissed={}",
                self.accounts_dismissed.join(",")
            ));
        }

        if !self.region_searched.is_empty() {
            lines.push(format!(
                "region_searched={}",
                self.region_searched.join(",")
            ));
        }

        if self.shared_env_default_applied {
            lines.push("shared_env_default_applied=true".to_string());
        }

        for (profile, color) in &self.account_colors {
            lines.push(format!("account_color.{profile}={color}"));
        }

        for (profile, order) in &self.profile_orders {
            lines.push(format!("profile_order.{profile}={order}"));
        }

        for (profile, tag) in &self.profile_env_tags {
            lines.push(format!("profile_env_tag.{profile}={tag}"));
        }

        for (account, region) in &self.account_regions {
            lines.push(format!("account_region.{account}={region}"));
        }

        for (scope, ids) in &self.favorites {
            lines.push(format!("favorite.{scope}={}", ids.join(",")));
        }

        for (kind, ids) in &self.resource_favorites {
            lines.push(format!("resource_favorite.{kind}={}", ids.join(",")));
        }

        for recent in &self.recents {
            lines.push(format!(
                "recent={}|{}|{}|{}|{}",
                recent.account_id,
                recent.region,
                recent.instance_id,
                recent.name.clone().unwrap_or_default(),
                recent.timestamp_unix
            ));
        }

        for (scope, filters) in &self.saved_filters {
            for saved in filters {
                lines.push(format!(
                    "saved_filter.{scope}={}|{}|{}|{}|{}|{}|{}",
                    saved.name,
                    saved.include_terms.join(","),
                    saved.exclude_terms.join(","),
                    saved.states.join(","),
                    if saved.only_ssm_managed { "1" } else { "0" },
                    saved.pinned_ids.join(","),
                    saved.account_ids.join(",")
                ));
            }
        }

        for preset in &self.port_forward_presets {
            lines.push(format!(
                "port_forward_preset={}|{}|{}",
                preset.name, preset.local_port, preset.remote_port
            ));
        }

        // Name and body are base64'd: config.ini is line-based and both may
        // contain '|', '=' or newlines. The hotkey is a plain canonical
        // string ("Ctrl+Shift+K") and stays readable.
        for script in &self.personal_scripts {
            lines.push(format!(
                "personal_script={}|{}|{}",
                encode_b64(&script.name),
                script.hotkey,
                encode_b64(&script.body)
            ));
        }

        // `name|ack|escalate|wait|match`, with name and match base64'd for the
        // reason personal_script's fields are: this file is line-based and
        // both are free text that may contain '|', '=' or newlines.
        for alert in &self.custom_alerts {
            lines.push(format!(
                "custom_alert={}|{}|{}|{}|{}",
                encode_b64(&alert.name),
                alert.ack_after_mins,
                u8::from(alert.escalate),
                alert.escalate_wait_mins,
                encode_b64(&alert.match_text),
            ));
        }

        for env in &self.user_environments {
            lines.push(format!(
                "account_env={}|{}|{}",
                env.account_id,
                env.name,
                env.vault_addr.as_deref().unwrap_or("")
            ));
        }

        if let Some(pat) = self.git_pat.as_deref().filter(|p| !p.is_empty()) {
            lines.push(format!("git_pat={}", encode_b64(pat)));
        }

        for (instance, path) in &self.file_browser_paths {
            lines.push(format!("fb_path.{instance}={path}"));
        }

        lines.push(String::new());
        lines.join("\n")
    }
}

fn encode_b64(raw: &str) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(raw)
}

fn decode_b64(raw: &str) -> Option<String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw.trim())
        .ok()?;
    String::from_utf8(bytes).ok()
}

/// `<b64 name>|<hotkey>|<b64 body>`. A script with an unreadable name or
/// body is dropped rather than surfaced half-decoded.
/// Whether an instance is a bastion, by the features.json primary/secondary
/// filters (case-insensitive substring of name or id). A blank filter
/// matches nothing here.
pub fn is_bastion_instance(id: &str, name: &str, primary: &str, secondary: &str) -> bool {
    let id = id.to_ascii_lowercase();
    let name = name.to_ascii_lowercase();
    [primary, secondary].iter().any(|f| {
        let f = f.trim().to_ascii_lowercase();
        !f.is_empty() && (id.contains(&f) || name.contains(&f))
    })
}

fn parse_personal_script(raw: &str) -> Option<PersonalScript> {
    let mut fields = raw.splitn(3, '|');
    let name = decode_b64(fields.next()?)?;
    let hotkey = fields.next().unwrap_or("").trim().to_string();
    let body = decode_b64(fields.next().unwrap_or(""))?;
    if name.trim().is_empty() {
        return None;
    }
    Some(PersonalScript { name, hotkey, body })
}

/// `name|ack|escalate|wait|match`. Dropped when it cannot be decoded or
/// would not pass the dialog's own checks: a line hand-edited to a zero escalate
/// wait or a blank match must not become a watcher that matches every
/// alert or escalates at once.
fn parse_custom_alert(raw: &str) -> Option<crate::custom_alerts::CustomAlert> {
    let mut f = raw.splitn(5, '|');
    let name = decode_b64(f.next()?)?;
    let ack_after_mins = crate::custom_alerts::parse_ack_mins(f.next()?)?;
    let escalate = f.next()?.trim() == "1";
    let wait_raw = f.next()?.trim();
    let match_text = decode_b64(f.next()?)?;
    if name.trim().is_empty() || match_text.trim().is_empty() {
        return None;
    }
    let escalate_wait_mins = if escalate {
        crate::custom_alerts::parse_mins(wait_raw)?
    } else {
        0
    };
    Some(crate::custom_alerts::CustomAlert {
        name,
        match_text,
        ack_after_mins,
        escalate,
        escalate_wait_mins,
    })
}

/// `<account id>|<ENV>|<vault addr>`.
///
/// Split into exactly three, so a Vault address containing `|` survives; the
/// environment name cannot, which is why Manage Accounts refuses one. An
/// entry missing either of the first two fields is dropped -- it would render
/// as a blank, unselectable dropdown row.
fn parse_account_env(raw: &str) -> Option<UserEnvironment> {
    let mut parts = raw.splitn(3, '|');
    let account_id = parts.next()?.trim();
    let name = parts.next()?.trim();
    if account_id.is_empty() || name.is_empty() {
        return None;
    }
    let vault_addr = parts
        .next()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string);
    Some(UserEnvironment {
        account_id: account_id.to_string(),
        name: name.to_string(),
        vault_addr,
    })
}

fn parse_recent(raw: &str) -> Option<RecentConnection> {
    let fields: Vec<&str> = raw.split('|').collect();
    if fields.len() < 5 {
        return None;
    }

    Some(RecentConnection {
        account_id: fields[0].trim().to_string(),
        region: fields[1].trim().to_string(),
        instance_id: fields[2].trim().to_string(),
        name: {
            let value = fields[3].trim();
            if value.is_empty() {
                None
            } else {
                Some(value.to_string())
            }
        },
        timestamp_unix: fields[4].trim().parse::<u64>().ok()?,
    })
}

fn parse_saved_filter(raw: &str) -> Option<SavedFilter> {
    let fields: Vec<&str> = raw.split('|').collect();
    if fields.len() < 4 {
        return None;
    }

    let name = fields[0].trim();
    if name.is_empty() {
        return None;
    }

    if fields.len() >= 6 {
        return Some(SavedFilter {
            name: name.to_string(),
            include_terms: split_csv(fields[1]),
            exclude_terms: split_csv(fields[2]),
            states: split_csv(fields[3]),
            only_ssm_managed: matches!(fields[4].trim(), "1" | "true" | "TRUE"),
            pinned_ids: split_csv(fields[5]),
            account_ids: fields.get(6).map(|f| split_csv(f)).unwrap_or_default(),
        });
    }
    if fields.len() >= 5 {
        return Some(SavedFilter {
            name: name.to_string(),
            include_terms: split_csv(fields[1]),
            exclude_terms: split_csv(fields[2]),
            states: split_csv(fields[3]),
            only_ssm_managed: matches!(fields[4].trim(), "1" | "true" | "TRUE"),
            pinned_ids: Vec::new(),
            account_ids: Vec::new(),
        });
    }

    let include_terms = {
        let value = fields[1].trim();
        if value.is_empty() {
            Vec::new()
        } else {
            vec![value.to_string()]
        }
    };

    Some(SavedFilter {
        name: name.to_string(),
        include_terms,
        exclude_terms: Vec::new(),
        states: split_csv(fields[2]),
        only_ssm_managed: matches!(fields[3].trim(), "1" | "true" | "TRUE"),
        pinned_ids: Vec::new(),
        account_ids: Vec::new(),
    })
}

fn parse_port_forward_preset(raw: &str) -> Option<PortForwardPreset> {
    let fields: Vec<&str> = raw.split('|').collect();
    if fields.len() < 3 {
        return None;
    }

    let name = fields[0].trim();
    if name.is_empty() {
        return None;
    }

    Some(PortForwardPreset {
        name: name.to_string(),
        local_port: fields[1].trim().parse::<u16>().ok()?,
        remote_port: fields[2].trim().parse::<u16>().ok()?,
    })
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_remembered_login_wins_and_round_trips() {
        let mut cfg = AppConfig::default();
        cfg.ssh_user_default.insert(AppConfig::vscode_key("acct", "CI"), "old.person".to_string());
        cfg.ansible_login = Some("new.person".to_string());
        assert_eq!(cfg.person_login("acct", "CI").as_deref(), Some("new.person"));
        assert_eq!(cfg.person_login("acct2", "SRCT").as_deref(), Some("new.person"));
        let back = AppConfig::parse(&cfg.to_text());
        assert_eq!(back.ansible_login.as_deref(), Some("new.person"));
        // A remembered ec2-user is not a person and is ignored.
        cfg.ansible_login = Some("ec2-user".to_string());
        assert_eq!(cfg.person_login("acct", "CI").as_deref(), Some("old.person"));
    }

    #[test]
    fn a_persons_login_carries_to_environments_nobody_configured() {
        let mut cfg = AppConfig::default();
        // One environment has the person's login saved; another only ec2-user.
        cfg.ssh_user_default.insert(AppConfig::vscode_key("acct", "CI"), "brandon.conrad".to_string());
        cfg.ssh_user_default.insert(AppConfig::vscode_key("acct2", "SRCT"), "ec2-user".to_string());
        assert_eq!(cfg.person_login("acct", "CI").as_deref(), Some("brandon.conrad"));
        assert_eq!(
            cfg.person_login("acct2", "SRCT").as_deref(),
            Some("brandon.conrad"),
            "an unconfigured environment uses the person login, not ec2-user"
        );
        // Nobody saved: no person login to offer.
        assert_eq!(AppConfig::default().person_login("acct", "CI"), None);
        // Most common wins; ties go to the alphabetically first.
        cfg.ssh_user_default.insert("a.b.X".to_string(), "zed.last".to_string());
        cfg.ssh_user_default.insert("a.b.Y".to_string(), "zed.last".to_string());
        assert_eq!(cfg.person_login("other", "ENV").as_deref(), Some("zed.last"));
    }

    #[test]
    fn a_cassandra_schedule_persists_per_environment_and_clears() {
        use crate::cassandra_cert::{SchedState, ScheduleRecord};
        let mut cfg = AppConfig::default();
        let rec = ScheduleRecord { when: 42, state: SchedState::Scheduled, nodes: vec![], domain: "d.net".into() };
        cfg.set_cassandra_schedule("123456789012", "dev1", &rec);
        let back = AppConfig::parse(&cfg.to_text());
        assert_eq!(back.cassandra_schedule("123456789012", "DEV1"), Some(rec.clone()));
        assert_eq!(back.cassandra_schedule("123456789012", "DEV2"), None);
        assert_eq!(back.all_cassandra_schedules().len(), 1);
        let mut back = back;
        back.clear_cassandra_schedule("123456789012", "dev1");
        assert_eq!(back.cassandra_schedule("123456789012", "DEV1"), None);
    }

    /// The record's openssl text carries `=` and newlines: the line-based
    /// config must give it back byte for byte.
    #[test]
    fn a_cassandra_schedule_with_real_openssl_text_round_trips() {
        use crate::cassandra_cert::{SchedState, ScheduleRecord, ScheduledNode};
        let cert = "subject= /CN=*.dev1.example.net\nissuer= /C=US/O=Example CA/CN=Example=Issuing CA\nnotBefore=Sep  3 07:01:23 2025 GMT\nnotAfter=Oct  3 08:01:22 2026 GMT\nserial=0A1B2C3D\n";
        let rec = ScheduleRecord {
            when: 1_900_000_000,
            state: SchedState::AwaitingConfirm,
            nodes: vec![
                ScheduledNode { instance_id: "i-1".into(), name: "cassandra-001".into(), before_cert: cert.into() },
                ScheduledNode { instance_id: "i-2".into(), name: "cassandra-002".into(), before_cert: String::new() },
            ],
            domain: "dev1.example.net".into(),
        };
        let mut cfg = AppConfig::default();
        cfg.set_cassandra_schedule("123456789012", "DEV1", &rec);
        let text = cfg.to_text();
        let line = text.lines().find(|l| l.starts_with("cassandra_schedule.")).expect("one line");
        assert!(line.contains("notAfter="), "{line}");
        let back = AppConfig::parse(&text);
        let got = back.cassandra_schedule("123456789012", "DEV1").expect("kept");
        assert_eq!(got, rec);
        assert_eq!(got.nodes[0].before_cert, cert);
    }

    #[test]
    fn the_last_cassandra_run_survives_a_save_and_load() {
        let mut cfg = AppConfig::default();
        let run = crate::cassandra_cert::LastRun {
            when: 5,
            kind: "rollback".into(),
            nodes: vec!["cassandra-001".into()],
            failed: vec![],
            old_not_after: Some(10),
            old_serial: None,
        };
        cfg.set_cassandra_last_run("123456789012", "dev1", &run);
        let text = cfg.to_text();
        assert!(text.contains("cassandra_run.123456789012.DEV1="), "{text}");
        let back = AppConfig::parse(&text);
        assert_eq!(back.cassandra_last_run("123456789012", "DEV1"), Some(run));
        assert_eq!(back.cassandra_last_run("123456789012", "DEV2"), None);
    }
    use super::*;

    /// The whole point of the strict accessors: an account hosting two
    /// environments must not let the one configured first become the
    /// default for the other. `resolve_*` deliberately still inherits —
    /// that is what Open in VS Code relies on.
    #[test]
    fn env_lookups_do_not_inherit_the_account_entry() {
        let mut cfg = AppConfig::default();
        // An account-wide entry, as the Settings dialog writes it.
        cfg.set_vscode_defaults("123456789012", "", "/keys/account.pem", "shared");
        cfg.set_bastion_selection("123456789012", "", "i-0account", "");

        // The inheriting resolvers see it...
        assert_eq!(
            cfg.resolve_pem("123456789012", "DEV2", "i-0x").as_deref(),
            Some("/keys/account.pem")
        );
        assert_eq!(cfg.resolve_ssh_user("123456789012", "DEV2"), "shared");
        assert!(cfg.bastion_selection("123456789012", "DEV2").is_some());

        // ...the strict ones do not.
        assert_eq!(cfg.env_pem("123456789012", "DEV2"), None);
        assert_eq!(cfg.env_ssh_user("123456789012", "DEV2"), "ec2-user");
        assert_eq!(cfg.env_bastion_selection("123456789012", "DEV2"), None);
    }

    /// Two environments in one account keep entirely separate entries.
    #[test]
    fn env_lookups_keep_two_environments_apart() {
        let mut cfg = AppConfig::default();
        cfg.set_port_forward_login(
            "123456789012",
            "DEV1",
            "i-0dev1",
            "",
            "alice",
            "/keys/dev1.pem",
        );
        cfg.set_port_forward_login(
            "123456789012",
            "DEV2",
            "i-0dev2",
            "",
            "bob",
            "/keys/dev2.pem",
        );

        assert_eq!(cfg.env_pem("123456789012", "DEV1").as_deref(), Some("/keys/dev1.pem"));
        assert_eq!(cfg.env_pem("123456789012", "DEV2").as_deref(), Some("/keys/dev2.pem"));
        assert_eq!(cfg.env_ssh_user("123456789012", "DEV1"), "alice");
        assert_eq!(cfg.env_ssh_user("123456789012", "DEV2"), "bob");
        assert_eq!(
            cfg.env_bastion_selection("123456789012", "DEV1"),
            Some(("i-0dev1".to_string(), String::new()))
        );
        assert_eq!(
            cfg.env_bastion_selection("123456789012", "DEV2"),
            Some(("i-0dev2".to_string(), String::new()))
        );
    }

    /// `MMODAL_ENV` is free text, so `dev1` and `DEV1` are one environment.
    /// `vscode_key` has always upper-cased for this reason; `bastion_key`
    /// did not, which gave such an account one pem entry but two bastion
    /// entries.
    #[test]
    fn bastion_selection_ignores_environment_casing() {
        let mut cfg = AppConfig::default();
        cfg.set_bastion_selection("123456789012", "dev1", "i-0primary", "i-0secondary");
        assert_eq!(
            cfg.env_bastion_selection("123456789012", "DEV1"),
            Some(("i-0primary".to_string(), "i-0secondary".to_string()))
        );
    }

    /// A pair written by a build that stored the tag's own casing is still
    /// found, so upper-casing the key does not make anyone re-pick.
    #[test]
    fn bastion_selection_reads_a_legacy_lowercase_key() {
        let mut cfg = AppConfig::default();
        cfg.bastion_selections.insert(
            "123456789012.dev1".to_string(),
            "i-0old|i-0oldsecond".to_string(),
        );
        assert_eq!(
            cfg.env_bastion_selection("123456789012", "dev1"),
            Some(("i-0old".to_string(), "i-0oldsecond".to_string()))
        );
    }

    /// All four values land under the keys the rest of the app already
    /// reads, so fixing a login here fixes Open in VS Code and the Scripts
    /// dialogs too — that shared storage is the point of the feature.
    #[test]
    fn set_port_forward_login_writes_pem_user_and_both_bastions() {
        let mut cfg = AppConfig::default();
        cfg.set_port_forward_login(
            "123456789012",
            "AUCT",
            "i-0primary",
            "i-0secondary",
            "bconrad",
            "/keys/auct.pem",
        );

        assert_eq!(
            cfg.resolve_pem("123456789012", "AUCT", "i-0primary").as_deref(),
            Some("/keys/auct.pem")
        );
        assert_eq!(cfg.resolve_ssh_user("123456789012", "AUCT"), "bconrad");
        assert_eq!(
            cfg.bastion_selection("123456789012", "AUCT"),
            Some(("i-0primary".to_string(), "i-0secondary".to_string()))
        );
    }

    /// Most environments have one bastion. Refusing an empty secondary
    /// would make the dialog unusable there, and the Scripts dialogs
    /// already accept a half-filled pair.
    #[test]
    fn set_port_forward_login_accepts_an_empty_secondary() {
        let mut cfg = AppConfig::default();
        cfg.set_port_forward_login(
            "123456789012",
            "AUCT",
            "i-0primary",
            "",
            "bconrad",
            "/keys/auct.pem",
        );
        assert_eq!(
            cfg.bastion_selection("123456789012", "AUCT"),
            Some(("i-0primary".to_string(), String::new()))
        );
    }

    /// The pem is added to the shared library, so a key chosen here shows
    /// up in the Open in VS Code dropdown rather than only in this dialog.
    #[test]
    fn set_port_forward_login_adds_the_pem_to_the_library() {
        let mut cfg = AppConfig::default();
        cfg.set_port_forward_login(
            "123456789012",
            "AUCT",
            "i-0primary",
            "",
            "bconrad",
            "/keys/auct.pem",
        );
        assert!(cfg.sorted_pem_library().iter().any(|p| p == "/keys/auct.pem"));
    }

    /// The dropdowns list keys by filename, so that — not the directory or
    /// the order they were discovered in — is what has to sort.
    #[test]
    fn sorted_pem_library_orders_by_filename() {
        let mut cfg = AppConfig::default();
        cfg.ssh_pem_library = vec![
            "/keys/zulu.pem".to_string(),
            "/other/Alpha.pem".to_string(),
            "/keys/mike.pem".to_string(),
            "/aaa/zulu.pem".to_string(),
        ];
        assert_eq!(
            cfg.sorted_pem_library(),
            vec![
                "/other/Alpha.pem".to_string(),
                "/keys/mike.pem".to_string(),
                "/aaa/zulu.pem".to_string(),
                "/keys/zulu.pem".to_string(),
            ]
        );
        // Storage order is untouched.
        assert_eq!(cfg.ssh_pem_library[0], "/keys/zulu.pem");
    }

    /// The pem, login and prompt opt-out are cached per environment, since
    /// one account can host several, each with its own key.
    #[test]
    fn vscode_settings_are_scoped_per_environment() {
        let mut cfg = AppConfig::default();
        // Account-wide values written by an older build.
        cfg.ssh_pem_default
            .insert("acct".to_string(), "/keys/acct.pem".to_string());
        cfg.ssh_user_default
            .insert("acct".to_string(), "ec2-user".to_string());

        // An environment with nothing of its own inherits the account's.
        assert_eq!(
            cfg.resolve_pem("acct", "DEV1", "i-1").as_deref(),
            Some("/keys/acct.pem")
        );
        assert_eq!(cfg.resolve_ssh_user("acct", "DEV1"), "ec2-user");

        cfg.set_vscode_defaults("acct", "DEV1", "/keys/dev1.pem", "jdoe");
        assert_eq!(
            cfg.resolve_pem("acct", "DEV1", "i-1").as_deref(),
            Some("/keys/dev1.pem")
        );
        assert_eq!(cfg.resolve_ssh_user("acct", "DEV1"), "jdoe");
        // A sibling environment is untouched.
        assert_eq!(
            cfg.resolve_pem("acct", "DEV2", "i-2").as_deref(),
            Some("/keys/acct.pem")
        );
        assert_eq!(cfg.resolve_ssh_user("acct", "DEV2"), "ec2-user");
        // The tag is free text: dev1 and DEV1 are one environment.
        assert_eq!(cfg.resolve_ssh_user("acct", "dev1"), "jdoe");
        // A per-instance override still beats both.
        cfg.ssh_pem_instance
            .insert("i-1".to_string(), "/keys/one.pem".to_string());
        assert_eq!(
            cfg.resolve_pem("acct", "DEV1", "i-1").as_deref(),
            Some("/keys/one.pem")
        );
    }

    /// Someone can lose access to an account for good, and a red banner that
    /// can never be satisfied is worse than no banner. Clearing silences that
    /// one failure without stopping the retry, so access coming back still
    /// brings the tunnel up by itself.
    #[test]
    fn clearing_a_tunnel_failure_silences_only_that_failure() {
        let mut cfg = AppConfig::default();
        let auth = "Prod needs authorizing — forwards start once it is";
        assert!(!cfg.tunnel_error_dismissed("acct", "DEV1", auth));

        cfg.dismiss_tunnel_error("acct", "DEV1", auth);
        assert!(cfg.tunnel_error_dismissed("acct", "DEV1", auth));
        // A different failure is never silenced by an old dismissal.
        assert!(!cfg.tunnel_error_dismissed("acct", "DEV1", "no pem saved"));
        // Nor is the same failure in another environment or account.
        assert!(!cfg.tunnel_error_dismissed("acct", "DEV2", auth));
        assert!(!cfg.tunnel_error_dismissed("other", "DEV1", auth));

        // Coming up clears it, so the next failure speaks up again.
        assert!(cfg.clear_tunnel_dismissal("acct", "DEV1"));
        assert!(!cfg.tunnel_error_dismissed("acct", "DEV1", auth));
        assert!(!cfg.clear_tunnel_dismissal("acct", "DEV1"));

        // Clearing is not the same as switching the tunnel off — it must
        // keep retrying, or access returning would go unnoticed.
        cfg.dismiss_tunnel_error("acct", "DEV1", auth);
        assert!(cfg.tunnel_enabled("acct", "DEV1"));
    }

    /// Opting out of the prompt in one environment must not opt out of the
    /// others, whose key and login are usually different.
    #[test]
    fn vscode_prompt_opt_out_does_not_leak_across_environments() {
        let mut cfg = AppConfig::default();
        cfg.suppress_vscode_prompt("acct", "DEV1");
        assert!(cfg.vscode_prompt_suppressed("acct", "DEV1"));
        assert!(cfg.vscode_prompt_suppressed("acct", "dev1"));
        assert!(!cfg.vscode_prompt_suppressed("acct", "DEV2"));
        assert!(!cfg.vscode_prompt_suppressed("acct", ""));
        assert!(!cfg.vscode_prompt_suppressed("other", "DEV1"));

        // An untagged instance keys on the account, which is also what an
        // older build wrote — that opt-out keeps working.
        cfg.suppress_vscode_prompt("acct", "");
        assert!(cfg.vscode_prompt_suppressed("acct", ""));

        // Clearing takes the account and every environment under it.
        assert!(cfg.clear_vscode_prompt_suppression("acct"));
        assert!(!cfg.vscode_prompt_suppressed("acct", "DEV1"));
        assert!(!cfg.vscode_prompt_suppressed("acct", ""));
        assert!(!cfg.clear_vscode_prompt_suppression("acct"));
    }

    /// Unticking a forward is remembered per environment, and storing the
    /// disabled names means a forward added to forwards.json later arrives
    /// switched on rather than silently missing.
    #[test]
    fn disabled_forwards_are_per_environment_and_round_trip() {
        let mut cfg = AppConfig::default();
        assert!(!cfg.forward_disabled("acct", "DEV1", "solr.example.net"));

        cfg.set_forward_disabled("acct", "DEV1", "solr.example.net", true);
        assert!(cfg.forward_disabled("acct", "DEV1", "solr.example.net"));
        // Case-insensitive, and scoped to the one environment.
        assert!(cfg.forward_disabled("acct", "dev1", "SOLR.example.net"));
        assert!(!cfg.forward_disabled("acct", "DEV2", "solr.example.net"));
        assert!(!cfg.forward_disabled("other", "DEV1", "solr.example.net"));
        // A forward nobody has ticked off is enabled.
        assert!(!cfg.forward_disabled("acct", "DEV1", "new.example.net"));

        // Re-ticking clears it, and empties drop out of the map entirely so
        // config.ini does not accumulate blank keys.
        cfg.set_forward_disabled("acct", "DEV1", "solr.example.net", false);
        assert!(!cfg.forward_disabled("acct", "DEV1", "solr.example.net"));
        assert!(cfg.disabled_forwards.is_empty());
    }

    #[test]
    fn user_forwards_are_per_environment_and_round_trip() {
        let mut cfg = AppConfig::default();
        cfg.add_user_forward(
            "acct",
            "dev1",
            crate::forwards::ForwardEntry {
                ip: "127.200.1.2".into(),
                host: "svc.example.net".into(),
                port: Some(8443),
            },
        );
        assert_eq!(cfg.user_forwards_for("acct", "DEV1").len(), 1);
        assert!(cfg.user_forwards_for("acct", "DEV2").is_empty());
        let text = cfg.to_text();
        let back = AppConfig::parse(&text);
        let got = back.user_forwards_for("acct", "DEV1");
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].host.as_str(), got[0].port), ("svc.example.net", Some(8443)));
        assert!(cfg.remove_user_forward("acct", "DEV1", "SVC.example.net"));
        assert!(cfg.user_forwards.is_empty());
    }

    #[test]
    fn hosts_file_path_falls_back_to_the_machine_default() {
        let mut cfg = AppConfig::default();
        assert_eq!(cfg.hosts_file_path(), crate::forwards::default_hosts_path());
        cfg.forwards_hosts_file = Some("  ".to_string());
        assert_eq!(cfg.hosts_file_path(), crate::forwards::default_hosts_path());
        cfg.forwards_hosts_file = Some("/tmp/my-hosts".to_string());
        assert_eq!(cfg.hosts_file_path(), "/tmp/my-hosts");
    }

    /// Names and bodies are base64'd, so a script whose body contains the
    /// field separator, an '=' or newlines survives a save/load cycle.
    #[test]
    fn personal_scripts_round_trip_through_config_text() {
        let mut cfg = AppConfig::default();
        cfg.personal_scripts = vec![
            PersonalScript {
                name: "Deploy | web".to_string(),
                hotkey: "Ctrl+Shift+K".to_string(),
                body: "cd /srv\nMSG='a=b|c'\ngit pull\n".to_string(),
            },
            PersonalScript {
                name: "Tail logs".to_string(),
                hotkey: String::new(),
                body: "tail -f /var/log/messages".to_string(),
            },
        ];

        let parsed = AppConfig::parse(&cfg.to_text());
        assert_eq!(parsed.personal_scripts, cfg.personal_scripts);
    }

    #[test]
    fn custom_alerts_round_trip_through_config_text() {
        use crate::custom_alerts::CustomAlert;
        let mut cfg = AppConfig::default();
        cfg.custom_alerts = vec![
            CustomAlert {
                name: "Disk | full = yes".to_string(),
                match_text: "disk space\nlow".to_string(),
                ack_after_mins: 2,
                escalate: true,
                escalate_wait_mins: 5,
            },
            CustomAlert {
                name: "  spaced \u{e9}\u{4e2d}  ".to_string(),
                match_text: "cpu".to_string(),
                ack_after_mins: 1,
                escalate: false,
                escalate_wait_mins: 0,
            },
        ];
        let parsed = AppConfig::parse(&cfg.to_text());
        assert_eq!(parsed.custom_alerts, cfg.custom_alerts);
    }

    #[test]
    fn a_config_with_no_custom_alerts_parses_to_none() {
        assert!(AppConfig::parse("").custom_alerts.is_empty());
    }

    #[test]
    fn an_unusable_custom_alert_line_is_skipped() {
        // bad base64, a zero escalate wait, a blank name, and a blank match text
        let good = {
            let mut c = AppConfig::default();
            c.custom_alerts = vec![crate::custom_alerts::CustomAlert {
                name: "ok".into(),
                match_text: "x".into(),
                ack_after_mins: 1,
                escalate: false,
                escalate_wait_mins: 0,
            }];
            c.to_text()
        };
        let line = good.lines().find(|l| l.starts_with("custom_alert=")).unwrap();
        let text = format!(
            "custom_alert=not-base64!!|1|0|0|also-bad\n\
             custom_alert=b2s=|1|1|0|eA==\n\
             custom_alert=|1|0|0|eA==\n\
             custom_alert=b2s=|1|0|0|\n\
             {line}\n"
        );
        let parsed = AppConfig::parse(&text);
        assert_eq!(parsed.custom_alerts.len(), 1, "only the good line survives");
        assert_eq!(parsed.custom_alerts[0].name, "ok");
    }

    #[test]
    fn bastion_pair_round_trips_per_environment() {
        let mut cfg = AppConfig::default();
        cfg.set_bastion_selection("111", "DEV1", "i-aaa", "i-bbb");
        cfg.set_bastion_selection("111", "DEV2", "i-ccc", "i-ddd");

        let parsed = AppConfig::parse(&cfg.to_text());
        assert_eq!(
            parsed.bastion_selection("111", "DEV1"),
            Some(("i-aaa".to_string(), "i-bbb".to_string()))
        );
        assert_eq!(
            parsed.bastion_selection("111", "DEV2"),
            Some(("i-ccc".to_string(), "i-ddd".to_string())),
            "two environments in one account must not share a slot"
        );
    }

    #[test]
    fn bastion_pair_for_an_untagged_account_uses_the_legacy_key() {
        let mut cfg = AppConfig::default();
        cfg.set_bastion_selection("222", "", "i-aaa", "i-bbb");

        assert!(
            cfg.to_text().contains("bastion_pair.222=i-aaa|i-bbb"),
            "an account with no environment keeps the pre-existing key"
        );
        assert_eq!(
            cfg.bastion_selection("222", ""),
            Some(("i-aaa".to_string(), "i-bbb".to_string()))
        );
    }

    #[test]
    fn legacy_account_level_pair_is_offered_to_every_environment() {
        // Written by a build that predated per-environment selection.
        let cfg = AppConfig::parse("bastion_pair.111=i-old1|i-old2\n");
        assert_eq!(
            cfg.bastion_selection("111", "DEV1"),
            Some(("i-old1".to_string(), "i-old2".to_string())),
            "an existing saved pair must not be lost on upgrade"
        );
    }

    #[test]
    fn per_environment_pair_wins_over_the_legacy_key() {
        let mut cfg = AppConfig::parse("bastion_pair.111=i-old1|i-old2\n");
        cfg.set_bastion_selection("111", "DEV1", "i-new1", "i-new2");

        assert_eq!(
            cfg.bastion_selection("111", "DEV1"),
            Some(("i-new1".to_string(), "i-new2".to_string()))
        );
        assert_eq!(
            cfg.bastion_selection("111", "DEV2"),
            Some(("i-old1".to_string(), "i-old2".to_string())),
            "an environment with no entry of its own still sees the legacy pair"
        );
    }

    #[test]
    fn bastion_pair_is_absent_for_an_unknown_account() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.bastion_selection("999", "DEV1"), None);
    }

    #[test]
    fn git_pat_round_trips_and_is_not_stored_in_the_clear() {
        let mut cfg = AppConfig::default();
        cfg.git_pat = Some("s3cr3t-token".to_string());

        let text = cfg.to_text();
        assert!(!text.contains("s3cr3t-token"));
        assert_eq!(
            AppConfig::parse(&text).git_pat.as_deref(),
            Some("s3cr3t-token")
        );
    }

    #[test]
    fn the_config_stores_nothing_for_the_fed_refresh() {
        // Signing in is the user's job: the app runs `fed up`, opens the
        // activation URL and copies the code, and that is all. It holds no
        // federation credential of any kind, so nothing here should mention
        // one. This also guards against a later "helpful" re-addition.
        let cfg = AppConfig::default();
        let text = cfg.to_text();
        for banned in [
            "fed_password",
            "fed_pass",
            "fed_secret",
            "fed_blob",
            "fed_username",
        ] {
            assert!(
                !text.contains(banned),
                "config.ini must carry no federation credential (found {banned})"
            );
        }
        // Keys left behind by an earlier build are simply unknown and
        // dropped, not carried forward.
        let legacy =
            AppConfig::parse("fed_password_blob=01000000d08c9d\nfed_username=bconrad\n");
        let round_tripped = legacy.to_text();
        assert!(!round_tripped.contains("fed_password_blob"));
        assert!(!round_tripped.contains("fed_username"));
    }

    #[test]
    fn bastion_browser_path_round_trips() {
        let mut cfg = AppConfig::default();
        cfg.default_bastion_browser_path = Some("/efs/home/{{user}}".to_string());
        let text = cfg.to_text();
        assert!(text.contains("default_bastion_browser_path=/efs/home/{{user}}"));
        assert_eq!(
            AppConfig::parse(&text).default_bastion_browser_path.as_deref(),
            Some("/efs/home/{{user}}")
        );

    }

    #[test]
    fn bastion_detection_uses_the_configured_filters() {
        assert!(is_bastion_instance("i-1", "prod-Bastion-a", "bastion", ""));
        assert!(is_bastion_instance("i-1", "jump-b", "", "JUMP"));
        assert!(!is_bastion_instance("i-1", "web-1", "bastion", "bastion"));
        // A blank filter claims nothing (unlike the dropdowns, where blank
        // shows all): otherwise every instance would count as a bastion.
        assert!(!is_bastion_instance("i-1", "web-1", "", "  "));
    }

    #[test]
    fn file_browser_paths_round_trip() {
        let mut cfg = AppConfig::default();
        cfg.set_file_browser_path("i-0abc123", "/home/efs/conrad1861");
        // A path containing '=' survives (split_once keeps the value whole).
        cfg.set_file_browser_path("i-0def456", "/opt/app?x=1");
        let parsed = AppConfig::parse(&cfg.to_text());
        assert_eq!(
            parsed.file_browser_path("i-0abc123").as_deref(),
            Some("/home/efs/conrad1861")
        );
        assert_eq!(
            parsed.file_browser_path("i-0def456").as_deref(),
            Some("/opt/app?x=1")
        );
        assert_eq!(parsed.file_browser_path("i-never"), None);
    }

    #[test]
    fn set_file_browser_path_ignores_blanks() {
        let mut cfg = AppConfig::default();
        cfg.set_file_browser_path("", "/x");
        cfg.set_file_browser_path("i-1", "  ");
        assert!(cfg.file_browser_paths.is_empty());
    }

    #[test]
    fn missing_scripts_and_pat_default_to_empty() {
        let cfg = AppConfig::parse("default_mode=live\n");
        assert!(cfg.personal_scripts.is_empty());
        assert_eq!(cfg.git_pat, None);
    }

    /// A corrupt entry is dropped, not surfaced half-decoded.
    #[test]
    fn undecodable_personal_script_is_skipped() {
        let cfg = AppConfig::parse("personal_script=not-base64!!|Ctrl+K|also-bad\n");
        assert!(cfg.personal_scripts.is_empty());
    }

    #[test]
    fn parse_config() {
        let raw = "\
            default_mode=live\n\
            default_terminal=kitty\n\
            default_region=us-west-2\n\
            env_keys=Env,Environment\n\
            account_region.123=us-east-1\n\
            favorite.123:us-east-1=i-1,i-2\n\
            recent=123|us-east-1|i-1|api|1730000000\n\
            saved_filter.123:us-east-1=prod-only|prod|running|1\n\
            port_forward_preset=ssh|2222|22\n\
        ";

        let cfg = AppConfig::parse(raw);
        assert_eq!(cfg.default_mode, Mode::Live);
        assert_eq!(cfg.default_terminal.as_deref(), Some("kitty"));
        assert_eq!(cfg.default_region.as_deref(), Some("us-west-2"));
        assert_eq!(
            cfg.account_regions.get("123").map(String::as_str),
            Some("us-east-1")
        );
        assert_eq!(cfg.favorites_for_scope("123", "us-east-1").len(), 2);
        assert_eq!(cfg.recents.len(), 1);
        assert_eq!(cfg.saved_filters_for_scope("123", "us-east-1").len(), 1);
        assert!(cfg.port_forward_presets.iter().any(|p| p.name == "ssh"));
    }

    #[test]
    fn resource_favorites_round_trip_through_the_file() {
        let mut cfg = AppConfig::default();
        let arn = "arn:aws:elasticloadbalancing:us-east-1:111122223333:targetgroup/app/73e2d6bc";
        assert!(cfg.toggle_resource_favorite("targetgroup", arn));
        assert!(cfg.toggle_resource_favorite("bucket", "app-assets"));
        assert!(cfg.is_resource_favorite("targetgroup", arn));

        let text = cfg.to_text();
        assert!(text.contains("resource_favorite.targetgroup="), "{text}");
        let back = AppConfig::parse(&text);
        assert!(back.is_resource_favorite("targetgroup", arn));
        assert!(back.is_resource_favorite("bucket", "app-assets"));
        // An ARN carries colons and slashes; neither may break the line format.
        assert_eq!(back.resource_favorites_for("targetgroup"), vec![arn]);
    }

    #[test]
    fn toggling_a_resource_favorite_twice_clears_it() {
        let mut cfg = AppConfig::default();
        assert!(cfg.toggle_resource_favorite("asg", "app-asg"));
        assert!(!cfg.toggle_resource_favorite("asg", "app-asg"));
        assert!(!cfg.is_resource_favorite("asg", "app-asg"));
    }

    /// **Case matters here, unlike for instance ids.** S3 allows
    /// `Alpha-Assets` and `alpha-assets` to be two different buckets, so
    /// folding case would let starring one un-star the other.
    #[test]
    fn resource_favorites_are_case_sensitive() {
        let mut cfg = AppConfig::default();
        cfg.toggle_resource_favorite("bucket", "Alpha-Assets");
        assert!(cfg.is_resource_favorite("bucket", "Alpha-Assets"));
        assert!(!cfg.is_resource_favorite("bucket", "alpha-assets"));
    }

    /// The two favorite stores must not read each other's lines: one key is
    /// a prefix of the other, so the load order is load-bearing.
    #[test]
    fn resource_favorites_do_not_collide_with_instance_favorites() {
        let mut cfg = AppConfig::default();
        cfg.toggle_favorite("123", "us-east-1", "i-abc");
        cfg.toggle_resource_favorite("asg", "app-asg");
        let back = AppConfig::parse(&cfg.to_text());
        assert!(back.is_favorite("123", "us-east-1", "i-abc"));
        assert!(back.is_resource_favorite("asg", "app-asg"));
        // Neither store swallowed the other's entry.
        assert_eq!(back.favorites_for_scope("123", "us-east-1"), vec!["i-abc"]);
        assert_eq!(back.resource_favorites_for("asg"), vec!["app-asg"]);
    }

    #[test]
    fn toggle_favorite_roundtrip() {
        let mut cfg = AppConfig::default();
        assert!(cfg.toggle_favorite("123", "us-east-1", "i-1"));
        assert!(cfg.is_favorite("123", "us-east-1", "i-1"));
        assert!(!cfg.toggle_favorite("123", "us-east-1", "i-1"));
        assert!(!cfg.is_favorite("123", "us-east-1", "i-1"));
    }

    #[test]
    fn recents_are_deduped_and_limited() {
        let mut cfg = AppConfig::default();
        cfg.recents.clear();

        for idx in 0..30u64 {
            cfg.add_recent_connection(RecentConnection {
                account_id: "123".to_string(),
                region: "us-east-1".to_string(),
                instance_id: format!("i-{idx}"),
                name: None,
                timestamp_unix: idx,
            });
        }

        assert_eq!(cfg.recents.len(), 20);
        assert_eq!(cfg.recents[0].instance_id, "i-29");

        cfg.add_recent_connection(RecentConnection {
            account_id: "123".to_string(),
            region: "us-east-1".to_string(),
            instance_id: "i-20".to_string(),
            name: Some("x".to_string()),
            timestamp_unix: 100,
        });

        assert_eq!(cfg.recents[0].instance_id, "i-20");
        assert_eq!(cfg.recents.len(), 20);
    }

    #[test]
    fn save_delete_filters() {
        let mut cfg = AppConfig::default();
        cfg.upsert_saved_filter(
            "123",
            "us-east-1",
            SavedFilter {
                name: "prod".to_string(),
                include_terms: vec!["prod".to_string()],
                exclude_terms: Vec::new(),
                states: vec!["running".to_string()],
                only_ssm_managed: true,
                pinned_ids: Vec::new(),
                account_ids: Vec::new(),
            },
        );

        assert_eq!(cfg.saved_filters_for_scope("123", "us-east-1").len(), 1);
        assert!(cfg.delete_saved_filter("123", "us-east-1", "prod"));
        assert_eq!(cfg.saved_filters_for_scope("123", "us-east-1").len(), 0);
    }

    #[test]
    fn config_roundtrip_keeps_new_fields() {
        let mut cfg = AppConfig::default();
        cfg.toggle_favorite("123", "us-east-1", "i-abc");
        cfg.add_recent_connection(RecentConnection {
            account_id: "123".to_string(),
            region: "us-east-1".to_string(),
            instance_id: "i-abc".to_string(),
            name: Some("api".to_string()),
            timestamp_unix: 11,
        });
        cfg.upsert_saved_filter(
            "123",
            "us-east-1",
            SavedFilter {
                name: "all".to_string(),
                include_terms: vec!["api".to_string(), "prod".to_string()],
                exclude_terms: vec!["legacy".to_string()],
                states: vec![],
                only_ssm_managed: false,
                pinned_ids: Vec::new(),
                account_ids: Vec::new(),
            },
        );
        cfg.upsert_port_forward_preset(PortForwardPreset {
            name: "mysql".to_string(),
            local_port: 3306,
            remote_port: 3306,
        });
        cfg.scroll_sensitivity = Some(5.0);

        let raw = cfg.to_text();
        let parsed = AppConfig::parse(&raw);

        assert!(parsed.is_favorite("123", "us-east-1", "i-abc"));
        assert_eq!(parsed.recents_for_scope("123", "us-east-1").len(), 1);
        assert_eq!(parsed.saved_filters_for_scope("123", "us-east-1").len(), 1);
        let saved = parsed.saved_filters_for_scope("123", "us-east-1");
        assert_eq!(saved[0].include_terms, vec!["api", "prod"]);
        assert_eq!(saved[0].exclude_terms, vec!["legacy"]);
        assert!(parsed
            .port_forward_presets
            .iter()
            .any(|p| p.name == "mysql"));
        assert_eq!(parsed.scroll_sensitivity, Some(5.0));
    }

    #[test]
    fn parse_saved_filter_backward_compatible_with_old_format() {
        let raw = "saved_filter.123:us-east-1=prod-only|prod|running|1\n";
        let cfg = AppConfig::parse(raw);
        let saved = cfg.saved_filters_for_scope("123", "us-east-1");
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].include_terms, vec!["prod"]);
        assert!(saved[0].exclude_terms.is_empty());
        assert_eq!(saved[0].states, vec!["running"]);
        assert!(saved[0].only_ssm_managed);
    }

    #[test]
    fn profile_order_round_trips_through_config_text() {
        let cfg = AppConfig::parse("profile_order.111=2\nprofile_order.222=0\n");
        assert_eq!(cfg.profile_orders.get("111"), Some(&2));
        assert_eq!(cfg.profile_orders.get("222"), Some(&0));

        let text = cfg.to_text();
        let again = AppConfig::parse(&text);
        assert_eq!(again.profile_orders, cfg.profile_orders);
    }

    #[test]
    fn profile_env_tag_round_trips_through_config_text() {
        let cfg = AppConfig::parse("profile_env_tag.999=Environment\n");
        assert_eq!(cfg.profile_env_tags.get("999").map(String::as_str), Some("Environment"));
        let again = AppConfig::parse(&cfg.to_text());
        assert_eq!(again.profile_env_tags, cfg.profile_env_tags);
    }

    /// The account's own key comes first, then MMODAL_ENV and its lower-case
    /// spelling, and the global `env_keys` list last.
    #[test]
    fn env_tag_keys_put_the_account_first_then_mmodal_env_then_the_global_list() {
        let mut cfg = AppConfig::default();
        cfg.profile_env_tags.insert("999".to_string(), "Stage".to_string());
        let keys = cfg.env_tag_keys_for("999");
        assert_eq!(
            keys,
            vec![
                "Stage".to_string(),
                "MMODAL_ENV".to_string(),
                "mmodal_env".to_string(),
                "Env".to_string(),
                "Environment".to_string(),
            ]
        );
    }

    /// `env_keys` is the LAST RESORT, never ahead of MMODAL_ENV.
    ///
    /// Pinned as a position rather than as a membership check because the
    /// first version of this shipped with `env_keys` ahead of `MMODAL_ENV`,
    /// which silently re-resolved every instance carrying a generic `Env` tag
    /// alongside its real one -- a regression for every existing user, and the
    /// exact failure class this work exists to remove.
    #[test]
    fn the_global_env_keys_list_never_outranks_mmodal_env() {
        let cfg = AppConfig::default();
        let keys = cfg.env_tag_keys_for("111");
        let mmodal = keys
            .iter()
            .position(|k| k == "MMODAL_ENV")
            .expect("MMODAL_ENV is always in the chain");
        for global in &cfg.tag_mapping.env_keys {
            let at = keys
                .iter()
                .position(|k| k == global)
                .expect("the global list still applies");
            assert!(
                at > mmodal,
                "{global} must sit after MMODAL_ENV, not before it"
            );
        }
    }

    /// An account with no configured key keeps exactly today's behaviour: the
    /// first key tried is MMODAL_ENV, which is what everything else in this
    /// app -- accounts.json, bastion_key, vscode_key, script_env -- is built
    /// around.
    #[test]
    fn an_unconfigured_account_still_starts_at_mmodal_env() {
        let cfg = AppConfig::default();
        let keys = cfg.env_tag_keys_for("111");
        assert_eq!(keys.first().map(String::as_str), Some("MMODAL_ENV"));
        assert!(!keys.is_empty());
    }

    /// The lower-case spelling is in the chain, because sim writes it and the
    /// GUI's own lookups carried an `or_else` for it before one resolution
    /// site existed. It must never come back as a second bypassing lookup.
    #[test]
    fn the_lower_case_mmodal_env_spelling_is_in_the_chain() {
        let cfg = AppConfig::default();
        let keys = cfg.env_tag_keys_for("111");
        let upper = keys.iter().position(|k| k == "MMODAL_ENV");
        let lower = keys.iter().position(|k| k == "mmodal_env");
        assert_eq!(upper, Some(0));
        assert_eq!(lower, Some(1), "the canonical spelling is tried first");
    }

    /// A blank configured key is dropped rather than matching a blank tag.
    #[test]
    fn a_blank_configured_key_is_ignored() {
        let mut cfg = AppConfig::default();
        cfg.profile_env_tags.insert("999".to_string(), "   ".to_string());
        let keys = cfg.env_tag_keys_for("999");
        assert!(!keys.iter().any(|k| k.trim().is_empty()));
    }

    /// No duplicates, so a configured key that is already in the global list
    /// is not probed twice.
    #[test]
    fn the_key_list_has_no_duplicates() {
        let mut cfg = AppConfig::default();
        cfg.profile_env_tags.insert("999".to_string(), "Env".to_string());
        let keys = cfg.env_tag_keys_for("999");
        assert_eq!(keys.iter().filter(|k| *k == "Env").count(), 1);
    }

    /// A non-numeric or blank order is dropped rather than defaulting to 0 --
    /// 0 is a real position (first), so guessing it would silently reorder the
    /// list on a typo.
    #[test]
    fn an_unreadable_profile_order_is_dropped() {
        let cfg = AppConfig::parse("profile_order.111=abc\nprofile_order.222=\nprofile_order.=3\n");
        assert!(cfg.profile_orders.is_empty());
    }

    /// The regression this whole feature rests on: config.ini's own profile
    /// entries used to be parsed and then thrown away by load(), so an account
    /// a user added vanished at the next launch.
    #[test]
    fn a_user_added_account_survives_the_bundled_list() {
        let cfg = AppConfig::parse(
            "profile_name.999=Sandbox\n\
             profile_account_id.999=999\n\
             profile_region.999=eu-west-1\n",
        );
        assert_eq!(cfg.profiles.len(), 1, "parse should read the user's entry");

        let bundled = vec![ProfileConfig {
            profile_id: "111".to_string(),
            display_name: "Dev".to_string(),
            account_id: "111".to_string(),
            region: Some("us-east-1".to_string()),
            sort_order: Some(1),
            color: None,
        }];

        let merged =
            crate::accounts::merge_profiles(bundled, &cfg.profiles, &cfg.profile_orders);

        assert_eq!(merged.len(), 2);
        let sandbox = merged
            .iter()
            .find(|p| p.profile_id == "999")
            .expect("the user's account must survive");
        assert_eq!(sandbox.display_name, "Sandbox");
        assert_eq!(sandbox.region.as_deref(), Some("eu-west-1"));
    }

    /// A bundled account must never be written back to `config.ini`.
    ///
    /// `to_text` used to write `profile_name.*` for every profile, which was
    /// inert while `load` replaced the list wholesale. Now that
    /// `merge_profiles` reads those entries back and keeps any id the bundled
    /// list does not carry, an account retired from a future
    /// `assets/accounts.json` would resurrect on every user's machine and
    /// never go away.
    #[test]
    fn to_text_writes_user_accounts_and_never_bundled_ones() {
        let bundled = crate::accounts::load_accounts();
        assert!(
            !bundled.is_empty(),
            "the bundled list must not be empty, or this test asserts nothing"
        );
        let mut cfg = AppConfig::default();
        cfg.profiles = bundled.clone();
        cfg.profiles.push(ProfileConfig {
            profile_id: "999999999999".to_string(),
            display_name: "Sandbox".to_string(),
            account_id: "999999999999".to_string(),
            region: Some("eu-west-1".to_string()),
            sort_order: None,
            color: None,
        });

        let text = cfg.to_text();

        assert!(
            text.contains("profile_name.999999999999=Sandbox"),
            "a user-only account must still round trip"
        );
        assert!(
            text.contains("profile_region.999999999999=eu-west-1"),
            "a user-only account's region must still round trip"
        );
        for b in &bundled {
            assert!(
                !text.contains(&format!("profile_name.{}=", b.profile_id)),
                "bundled account {} must not be written back to config.ini",
                b.profile_id
            );
            assert!(
                !text.contains(&format!("profile_account_id.{}=", b.profile_id)),
                "bundled account {} must not be written back to config.ini",
                b.profile_id
            );
            assert!(
                !text.contains(&format!("profile_region.{}=", b.profile_id)),
                "bundled account {} must not be written back to config.ini",
                b.profile_id
            );
        }
    }

    /// **`ProfileConfig.color` is not a persisted field**, and the round trip
    /// is where that has to be established, because nothing else says so.
    /// `to_text` writes only `profile_name.*`, `profile_account_id.*` and
    /// `profile_region.*` for a user account, and `parse` rebuilds every
    /// profile with `color: None`.
    ///
    /// The discovery wizard set that field and nothing else, so a colour picked
    /// there applied immediately and vanished at the next launch with no word.
    /// `account_color.<id>` is the store that survives -- the one
    /// `apply_manage_accounts` writes, and the one `build_account_color_map`
    /// consults *ahead of* `ProfileConfig.color`.
    #[test]
    fn an_account_colour_survives_only_in_account_colors_never_on_the_profile() {
        let mut cfg = AppConfig::default();
        cfg.profiles.push(ProfileConfig {
            profile_id: "999999999999".to_string(),
            display_name: "Sandbox".to_string(),
            account_id: "999999999999".to_string(),
            region: None,
            sort_order: None,
            color: Some("#2ea043".to_string()),
        });

        // The field alone: written nowhere, read back as nothing.
        let back = AppConfig::parse(&cfg.to_text());
        assert_eq!(
            back.profiles
                .iter()
                .find(|p| p.profile_id == "999999999999")
                .and_then(|p| p.color.clone()),
            None,
            "ProfileConfig.color does not round trip and never did"
        );
        assert!(
            back.account_colors.is_empty(),
            "setting the field does not populate the store that persists"
        );

        // The store that does. This is what the wizard must write.
        cfg.account_colors
            .insert("999999999999".to_string(), "#2ea043".to_string());
        let text = cfg.to_text();
        assert!(text.contains("account_color.999999999999=#2ea043"), "{text}");
        let back = AppConfig::parse(&text);
        assert_eq!(
            back.account_colors.get("999999999999").map(String::as_str),
            Some("#2ea043"),
            "the hex must survive to_text -> parse"
        );
    }

    #[test]
    fn account_env_round_trips_through_config_text() {
        let cfg = AppConfig::parse(
            "account_env=111|DEV1|https://vault.dev1:8200\naccount_env=111|DEV2|\n",
        );
        assert_eq!(cfg.user_environments.len(), 2);
        assert_eq!(cfg.user_environments[0].account_id, "111");
        assert_eq!(cfg.user_environments[0].name, "DEV1");
        assert_eq!(
            cfg.user_environments[0].vault_addr.as_deref(),
            Some("https://vault.dev1:8200")
        );
        // A blank Vault address is None, not Some(""), so every consumer can
        // ask one question instead of two.
        assert_eq!(cfg.user_environments[1].vault_addr, None);

        let again = AppConfig::parse(&cfg.to_text());
        assert_eq!(again.user_environments, cfg.user_environments);
    }

    /// An entry naming no account or no environment is unusable -- it would
    /// render as a blank, unselectable dropdown row.
    #[test]
    fn an_incomplete_account_env_is_skipped() {
        let cfg = AppConfig::parse("account_env=|DEV1|\naccount_env=111||\naccount_env=111\n");
        assert!(cfg.user_environments.is_empty());
    }

    #[test]
    fn accounts_dismissed_round_trips_through_config_text() {
        let cfg = AppConfig::parse("accounts_dismissed=111,222\n");
        assert_eq!(cfg.accounts_dismissed, vec!["111", "222"]);
        let again = AppConfig::parse(&cfg.to_text());
        assert_eq!(again.accounts_dismissed, cfg.accounts_dismissed);
    }

    /// An empty list writes no line at all, so the file does not accrete a
    /// blank key on every save.
    #[test]
    fn an_empty_dismissed_list_writes_no_line() {
        let cfg = AppConfig::default();
        assert!(!cfg.to_text().contains("accounts_dismissed"));
    }

    /// The record that stops an empty account paying for a full region sweep
    /// on every launch is only worth having if it survives the restart.
    #[test]
    fn region_searched_round_trips_through_config_text() {
        let cfg = AppConfig::parse("region_searched=111,222\n");
        assert_eq!(cfg.region_searched, vec!["111", "222"]);
        let again = AppConfig::parse(&cfg.to_text());
        assert_eq!(again.region_searched, cfg.region_searched);
    }

    /// Same rule as every other list here: nothing searched yet writes no
    /// line, so the file does not accrete a blank key on every save.
    #[test]
    fn an_empty_region_searched_list_writes_no_line() {
        let cfg = AppConfig::default();
        assert!(!cfg.to_text().contains("region_searched"));
    }

    #[test]
    fn the_terminal_syntax_switch_defaults_on_and_parses_off() {
        assert!(!AppConfig::parse("").terminal_syntax_off);
        assert!(AppConfig::parse("terminal_syntax_off=1\n").terminal_syntax_off);
    }
}
