//! Compiled-in build-time feature gates.
//!
//! The JSON in `assets/features.json` is baked into the binary at build
//! time (like `assets/accounts.json`). An admin edits that file and
//! rebuilds to change what the app exposes — end users cannot flip these
//! at runtime. This is intentional for destructive actions such as
//! deleting a user.

use serde::{Deserialize, Deserializer};

/// Accept a JSON array, a single string, or a comma-separated string, and
/// return the trimmed non-empty entries.
///
/// Config that started as one value and grew into a list is a common source of
/// churn; taking both spellings means an admin's existing file keeps working
/// and `"a.com, b.com"` does the obvious thing instead of silently becoming one
/// domain nothing can match.
fn string_or_list<'de, D>(deserializer: D) -> std::result::Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }

    let raw = match OneOrMany::deserialize(deserializer)? {
        OneOrMany::One(s) => s.split(',').map(str::to_string).collect(),
        OneOrMany::Many(v) => v,
    };
    Ok(raw
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect())
}

/// Same as [`string_or_list`], but lower-cases every entry.
///
/// For values compared against an email address, which is case-insensitive:
/// the address is lower-cased before the comparison, so a `".CW"` written in
/// features.json would otherwise become a suffix that can never match.
fn string_or_list_lower<'de, D>(deserializer: D) -> std::result::Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(string_or_list(deserializer)?
        .into_iter()
        .map(|s| s.to_lowercase())
        .collect())
}

/// Compiled-in feature flags from `assets/features.json`, obfuscated at build
/// time (see [`crate::obf_core`]) so the gate config, bastion filters and Jira
/// alert settings do not sit in the binary as readable JSON. `build.rs` writes
/// the scrambled blob; [`bundled_features`] unscrambles it.
const BUNDLED_FEATURES_OBF: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/features.json.obf"));

fn bundled_features() -> String {
    let plain = crate::obf_core::obf_transform(BUNDLED_FEATURES_OBF);
    String::from_utf8(plain).expect("bundled features.json is valid UTF-8")
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct Features {
    /// Expose the destructive "delete_user.sh" entry in the Scripts menu.
    pub allow_delete_user: bool,
    /// Substring filter for the primary-bastion dropdown in the Scripts
    /// dialog: only instances whose name or id contains this (case-
    /// insensitive) are shown. Empty means show all.
    pub primary_bastion_filter: String,
    /// Substring filter for the secondary-bastion dropdown.
    pub secondary_bastion_filter: String,
    /// Usernames that delete_user must never remove (case-insensitive).
    /// Defaults to a safe built-in set; edit in features.json to extend.
    pub protected_users: Vec<String>,
    /// On-call Alerts button: Jira site + who may see it.
    pub alerts: AlertsFeature,
    /// "Jira Tickets" button: who may see it.
    pub jira: JiraFeature,
    /// Git PAT + credential setup + default hotkey scripts: who gets them.
    pub personal_scripts: PersonalScriptsFeature,
    /// "Vault IAM Access" entry in the Scripts menu: who may see it.
    pub vault_iam: VaultIamFeature,
    /// "Vault Health Check" entry in the Scripts menu: who may see it.
    pub vault_health: VaultHealthFeature,
    /// "Bastion User Sync" entry in the Scripts menu: who may see it.
    pub user_sync: UserSyncFeature,
    /// "Send test escalation" action: who may see it.
    pub on_call_test: OnCallTestFeature,
    /// Outlook "access email" automation config (Windows only). Controls
    /// how the post-create email is encrypted and whether it may auto-send.
    pub access_email: AccessEmailConfig,
    /// Automatic `fed up` credential refresh: who gets it and how it is timed.
    pub fed_auth: FedAuthFeature,
    /// Unattended reaper remediation: who may run it, and every tunable.
    pub reaper: ReaperFeature,
    /// Unattended pingdom acknowledge-and-escalate: who may run it, and
    /// every tunable.
    pub pingdom: PingdomFeature,
    /// Unattended unhealthy-host remediation: acknowledge, terminate the
    /// unhealthy instance, escalate. Who may run it, and every tunable.
    pub unhealthy_host: UnhealthyHostFeature,
    /// Unattended instance-age remediation: acknowledge, terminate the aged
    /// instance so the ASG replaces it, escalate. Who may run it, and every
    /// tunable.
    pub instance_age: InstanceAgeFeature,
    pub grafana: GrafanaFeature,
    /// Node-exporter watcher: acknowledge, fix node_exporter on the node,
    /// refresh dependents, escalate.
    pub node_exporter_fix: NodeExporterFixFeature,
    /// Disk-utilization watcher: acknowledge, grow the volume, wait.
    pub disk_grow: DiskGrowFeature,
    /// Start / Stop / Restart from the Inventory right-click menu: who may
    /// see the entries.
    pub instance_power: InstancePowerFeature,
    /// Scripts -> Fix Duplicate UUID: who may run it.
    pub duplicate_uuid: DuplicateUuidFeature,
    pub tag_update: TagUpdateFeature,
    /// Add/Update alert dialog and its poll thread: who may use it.
    pub custom_alerts: CustomAlertsFeature,
    /// Scripts -> Cassandra Cert: who may see it, and its tunables.
    pub cassandra_cert: CassandraCertFeature,
    /// Scripts -> On-Call -> Agent Remediation: who may run it, and its
    /// tunables.
    pub agent_remediation: AgentRemediationFeature,
    /// Inventory resource sub-tabs: which target groups have their health
    /// fetched first. A preference, not a gate.
    pub resources: ResourcesFeature,
}

/// The `fed_auth` section of `assets/features.json`.
///
/// Gates the automatic `fed up` refresh: the app runs the corporate
/// federation CLI when the cached credentials **expire**, retrying a failure
/// for 10 minutes before standing down.
///
/// Expiry-driven rather than on a timer: `fed_expire` in `~/.aws/credentials`
/// already says exactly when the credentials die, so there is nothing to gain
/// from asking on a clock. It also makes the feature testable — backdate
/// `fed_expire` and the run fires within a second, because the credentials
/// file is already watched by mtime.
///
/// It ships disabled with an empty allow-list and needs both, so a stray
/// `["*"]` cannot switch it on for a whole site.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct FedAuthFeature {
    /// Master switch. Off in the shipped file.
    pub enabled: bool,
    /// OS usernames allowed to use it (case-insensitive). `["*"]` means
    /// everyone, an empty list means nobody. Shipped empty.
    pub allowed_users: Vec<String>,
    /// The command to run, as argv. Empty falls back to `["fed", "up"]`.
    pub command: Vec<String>,
    /// Seconds between attempts while retrying a failure. 0 uses the default
    /// (120). Also the minimum gap between any two attempts, so an expiry
    /// that `fed up` does not clear cannot spin.
    pub retry_interval_secs: u64,
    /// Seconds to keep retrying before giving up. 0 uses the default (600).
    pub retry_window_secs: u64,
    /// Seconds between attempts when the failure is only a missing account
    /// entitlement -- signed in fine, but `fed` reports no access to one
    /// account and gives a URL to request it. 0 uses the default (30).
    ///
    /// Much shorter than `retry_interval_secs` on purpose: the sign-in
    /// already worked, and an entitlement usually lands within a minute, so
    /// the general interval spends most of its time waiting for something
    /// that has already happened.
    pub access_retry_interval_secs: u64,
    /// Seconds one `fed up` may run before it is stopped. 0 uses the default
    /// (300).
    ///
    /// `fed up` blocks until the device authorization is approved, so a
    /// sign-in nobody finishes would otherwise pin the worker forever — and
    /// with it every later expiry, since only one run happens at a time.
    /// Long enough for a human to work through the Okta pages, short enough
    /// that an abandoned one recovers on its own.
    pub run_timeout_secs: u64,
    /// Drive the Okta sign-in automatically rather than handing the user the
    /// activation page: type the code, the username and the password from
    /// Windows Credential Manager, then confirm the MFA prompt.
    ///
    /// **Off in the shipped file, and separate from `enabled` on purpose.**
    /// Typing a domain password into an identity provider and clicking
    /// through MFA is behaviour an EDR scores as credential theft, and this
    /// app has a CrowdStrike quarantine in its history. With this off the
    /// feature still does the useful part — it runs `fed up` on expiry, opens
    /// the page and copies the code — and never synthesises a keystroke.
    ///
    /// When on it is the *primary* path, but not the only one: if the script
    /// is missing, no password is stored, or the focus guard trips, it falls
    /// back to opening the page and copying the code.
    ///
    /// Gated by [`Self::auto_sign_in_allowed_users`] as well, so a site can
    /// give everyone the refresh and only some people the automation.
    pub auto_sign_in: bool,
    /// OS usernames additionally allowed the automatic sign-in.
    ///
    /// Separate from `allowed_users` and empty by default, so being handed
    /// the refresh does not hand you the automation -- the same stance
    /// `vault_iam.delete_allowed_users` takes. A user must be on **both**
    /// lists, and `auto_sign_in` must be on, for a keystroke to be
    /// synthesised.
    pub auto_sign_in_allowed_users: Vec<String>,
    /// Window-title fragments the browser step accepts before it will type
    /// anything, matched case-insensitively; **any** one matching is enough.
    /// This is the focus guard: a mistimed keystroke must never put a domain
    /// password into whatever window happens to be frontmost.
    ///
    /// A list rather than one string because the sign-in walks several pages
    /// — activation, username, password, MFA — and they do not share a title.
    /// A single fragment that matches the first page will abort on a later
    /// one. Accepts a JSON array, one string, or a comma-separated string.
    /// Empty falls back to the shipped set.
    #[serde(deserialize_with = "string_or_list")]
    pub browser_title_match: Vec<String>,
    /// Arguments passed to Chrome ahead of the activation URL. Empty falls
    /// back to `--new-window`.
    ///
    /// That default is load-bearing: with Chrome already running, a bare
    /// `chrome.exe <url>` opens a *tab* in whatever window exists, which may
    /// be minimised, behind other windows, or on another virtual desktop.
    /// The sign-in then times out waiting for a foreground window, on a page
    /// that loaded fine but nowhere it could be typed into.
    ///
    /// A separate profile (`--user-data-dir=...`) is *not* the default:
    /// remembered-device cookies live in the profile, so a fresh one tends to
    /// invite more verification rather than less.
    #[serde(deserialize_with = "string_or_list")]
    pub chrome_args: Vec<String>,
    /// Close the browser window the sign-in drove once `fed up` reports the
    /// credentials renewed. Shipped on.
    ///
    /// Closes that **window** -- `WM_CLOSE` to the handle the script
    /// reported -- never the `chrome.exe` process, which with `--new-window`
    /// is shared with whatever else the user has open. Only ever a window the
    /// automation itself opened and drove; a sign-in the user finished by
    /// hand is left alone.
    pub close_browser_on_success: bool,
    /// Process names accepted at the **MFA confirm step only**, matched
    /// case-insensitively as an unanchored regex. Empty falls back to
    /// `chrome|okta`.
    ///
    /// Okta Verify owns that prompt in its own borderless, centred window --
    /// it looks like a Chrome popup but is a separate process, so the
    /// chrome-only focus guard refuses it and the sign-in stops one keystroke
    /// from done.
    ///
    /// Only this step is widened, and only because it types no secret: it is
    /// a bare Enter. Every step that types the code, the username or the
    /// password still requires Chrome. The title check applies throughout.
    #[serde(deserialize_with = "string_or_list")]
    pub mfa_process_match: Vec<String>,
    /// Windows Credential Manager target name holding the federation
    /// password. Empty falls back to `ec2-manager-fed`.
    ///
    /// The password is **never** stored by this app — the script reads the
    /// vault at the moment it needs it, so it can be set or revoked entirely
    /// outside the app with `cmdkey` or Control Panel.
    pub credential_target: String,
}

impl FedAuthFeature {
    /// True when `user` may use the automatic refresh. Requires both the
    /// master switch and the allow-list — see the note on [`FedAuthFeature`].
    pub fn is_allowed_user(&self, user: &str) -> bool {
        self.enabled && user_in_list(&self.allowed_users, user)
    }

    /// The command to run, falling back to `fed up`.
    pub fn resolved_command(&self) -> Vec<String> {
        let argv: Vec<String> = self
            .command
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if argv.is_empty() {
            vec!["fed".to_string(), "up".to_string()]
        } else {
            argv
        }
    }

    /// The retry timings, with 0 meaning "use the default".
    pub fn retry_policy(&self) -> crate::fed_auth::RetryPolicy {
        let d = crate::fed_auth::RetryPolicy::default();
        let or_default = |secs: u64, fallback: std::time::Duration| {
            if secs == 0 {
                fallback
            } else {
                std::time::Duration::from_secs(secs)
            }
        };
        crate::fed_auth::RetryPolicy {
            interval: or_default(self.retry_interval_secs, d.interval),
            window: or_default(self.retry_window_secs, d.window),
            access_interval: or_default(self.access_retry_interval_secs, d.access_interval),
        }
    }

    /// How long one `fed up` may run before it is stopped.
    pub fn run_timeout(&self) -> std::time::Duration {
        if self.run_timeout_secs == 0 {
            std::time::Duration::from_secs(300)
        } else {
            std::time::Duration::from_secs(self.run_timeout_secs)
        }
    }

    /// True when the automatic sign-in should run for `user`.
    ///
    /// Needs all three: the feature gate, the master switch, and this user on
    /// the sign-in list. Fails closed at every step -- see the note on
    /// [`Self::auto_sign_in_allowed_users`].
    pub fn auto_sign_in_for(&self, user: &str) -> bool {
        self.is_allowed_user(user)
            && self.auto_sign_in
            && user_in_list(&self.auto_sign_in_allowed_users, user)
    }

    /// The window-title fragments the browser step accepts, as the
    /// pipe-separated form the script parses. Never empty — that check is
    /// what keeps the password out of the wrong window, so an empty config
    /// falls back to the shipped set rather than disabling it.
    ///
    /// `|` is the separator because a window title will not contain one.
    pub fn resolved_title_match(&self) -> String {
        let joined = self
            .browser_title_match
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("|");
        if joined.is_empty() {
            "okta|sign in|verify".to_string()
        } else {
            joined
        }
    }

    /// Arguments handed to Chrome, space-joined for the script. Never empty
    /// -- see the note on [`Self::chrome_args`].
    pub fn resolved_chrome_args(&self) -> String {
        let joined = self
            .chrome_args
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if joined.is_empty() {
            "--new-window".to_string()
        } else {
            joined
        }
    }

    /// Process names the MFA confirm step accepts, pipe-joined for the
    /// script. Never empty -- a blank pattern would match every process and
    /// remove the check entirely.
    pub fn resolved_mfa_process_match(&self) -> String {
        let joined = self
            .mfa_process_match
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("|");
        if joined.is_empty() {
            "chrome|okta".to_string()
        } else {
            joined
        }
    }

    /// The Credential Manager target name, falling back to `ec2-manager-fed`.
    /// Never empty — an empty target would read whatever happens to be first
    /// in the vault.
    pub fn resolved_credential_target(&self) -> String {
        let t = self.credential_target.trim();
        if t.is_empty() {
            "ec2-manager-fed".to_string()
        } else {
            t.to_string()
        }
    }
}

/// Shared allow-list match used by every `allowed_users` gate: OS username,
/// trimmed and case-insensitive, with `"*"` meaning everyone. An empty user
/// never matches, so a missing `USER`/`USERNAME` fails closed.
fn user_in_list(allowed: &[String], user: &str) -> bool {
    let u = user.trim();
    if u.is_empty() {
        return false;
    }
    allowed.iter().any(|a| {
        let a = a.trim();
        a == "*" || a.eq_ignore_ascii_case(u)
    })
}

/// The `vault_iam` section of `assets/features.json`.
///
/// Gates the **Vault IAM Access** entry in the Scripts menu, which writes a
/// Vault policy and an AWS-auth role from a bastion. The shipped file sets
/// `["*"]` (everyone); the `Default` below is empty so a malformed features.json
/// hides the entry rather than exposing it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct VaultIamFeature {
    /// OS usernames allowed to see the entry (case-insensitive).
    /// `["*"]` for everyone, an empty list for nobody.
    pub allowed_users: Vec<String>,
    /// OS usernames additionally allowed to see the destructive **Vault IAM
    /// Delete** entry, which removes a role and its policy. Separate from
    /// `allowed_users` and empty by default, so creating does not imply
    /// deleting — the same stance `allow_delete_user` takes.
    pub delete_allowed_users: Vec<String>,
}

impl VaultIamFeature {
    /// True when `user` may see the Vault IAM Access entry.
    pub fn is_allowed_user(&self, user: &str) -> bool {
        user_in_list(&self.allowed_users, user)
    }

    /// True when `user` may see the Vault IAM Delete entry. Being on the
    /// create list is not enough — delete has its own list.
    pub fn is_delete_allowed_user(&self, user: &str) -> bool {
        user_in_list(&self.delete_allowed_users, user)
    }
}

/// The `vault_health` section of `assets/features.json`.
///
/// Gates the **Vault Health Check** entry in the Scripts menu, which opens
/// root shells on two Vault boxes and runs read-only checks. `["*"]` means
/// everyone (the maintainer's decision, as for `vault_iam`); the `Default`
/// is empty so a malformed features.json hides the entry.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct VaultHealthFeature {
    /// OS usernames allowed to see the entry (case-insensitive).
    pub allowed_users: Vec<String>,
}

impl VaultHealthFeature {
    /// True when `user` may see the Vault Health Check entry.
    pub fn is_allowed_user(&self, user: &str) -> bool {
        user_in_list(&self.allowed_users, user)
    }
}

/// The `user_sync` section of `assets/features.json`.
///
/// Gates **Bastion User Sync**, which compares the accounts on a pair of
/// bastions and can create the ones missing from either, plus install the
/// cron entry that keeps doing it. It reads and writes accounts on both
/// boxes, so it ships with an empty list — the same fail-closed stance as
/// `alerts`, `personal_scripts` and `vault_iam.delete_allowed_users`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct UserSyncFeature {
    /// OS usernames allowed to see the entry (case-insensitive).
    /// `["*"]` for everyone, an empty list for nobody. Shipped empty.
    pub allowed_users: Vec<String>,
}

impl UserSyncFeature {
    /// True when `user` may see the Bastion User Sync entry.
    pub fn is_allowed_user(&self, user: &str) -> bool {
        user_in_list(&self.allowed_users, user)
    }
}

/// The `instance_power` section of `assets/features.json`.
///
/// Gates the **Start instance / Stop instance / Restart** entries on the
/// Inventory tab's right-click menu. These write live AWS state — a stop
/// takes down whatever is running on the box — so it ships with `enabled`
/// false *and* an empty allow-list, and needs both, the same two-key stance
/// `reaper` and `fed_auth` take. A stray `["*"]` copied into the file
/// therefore cannot arm it for a whole site on its own.
///
/// One list covers all three actions rather than splitting Start off: an
/// account that may start an instance is already choosing to spend money on
/// it, and a two-list gate that nobody configures separately is a gate that
/// reads as noise.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct InstancePowerFeature {
    /// Master switch. Shipped false.
    pub enabled: bool,
    /// OS usernames allowed to see the entries (case-insensitive).
    /// `["*"]` for everyone, an empty list for nobody. Shipped empty.
    pub allowed_users: Vec<String>,
}

impl InstancePowerFeature {
    /// True when `user` is named on the allow-list.
    pub fn is_allowed_user(&self, user: &str) -> bool {
        user_in_list(&self.allowed_users, user)
    }
}

/// The `duplicate_uuid` section of `assets/features.json`.
///
/// Gates **Scripts -> Fix Duplicate UUID**, which can rewrite XFS UUIDs and
/// vfat volume IDs on the secondary disks of the instances it is aimed at.
/// Both keys are required (`enabled` and a matching `allowed_users` entry).
/// `"*"` **is** honoured, at the maintainer's request (2026-12-04): everyone
/// with the build may run it. The Check-then-Apply gate still applies. Ships
/// closed.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct DuplicateUuidFeature {
    /// Master switch. Shipped false.
    pub enabled: bool,
    /// OS usernames for the feature; `"*"` means everyone. Shipped empty.
    pub allowed_users: Vec<String>,
}

impl DuplicateUuidFeature {
    /// True when `user` is on the list (or it holds `"*"`), whether or not the
    /// feature is enabled. Decides who reads its log lines; see [`user_in_list`].
    pub fn is_listed_user(&self, user: &str) -> bool {
        user_in_list(&self.allowed_users, user)
    }
}

/// The `tag_update` section of `assets/features.json`.
///
/// Gates **Scripts -> Update Tag**, which writes an EC2 tag on every instance
/// it is aimed at. `ApplicationName` and `MMODAL_ENV` drive inventories, alerts
/// and the watchers, so both keys are required (`enabled` and a named user);
/// `"*"` is **not** honoured. Ships closed.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct TagUpdateFeature {
    /// Master switch. Shipped false.
    pub enabled: bool,
    /// OS usernames who may use it. Shipped empty.
    pub allowed_users: Vec<String>,
}

/// The `custom_alerts` section of `assets/features.json`.
///
/// Gates the **Add/Update alert** dialog and the poll thread behind it: the
/// user-defined watchers that acknowledge a matching on-call alert after a
/// delay and escalate if it is still open. This acknowledges live pages and
/// can ring a phone, so both keys are required and `"*"` is **not** honoured,
/// exactly as for `pingdom` and `reaper`. Ships closed.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct CustomAlertsFeature {
    /// Master switch. Shipped false.
    pub enabled: bool,
    /// OS usernames who may use it (case-insensitive, trimmed). Shipped
    /// empty. A user not named here sees none of the feature.
    pub allowed_users: Vec<String>,
}

impl CustomAlertsFeature {
    /// True when `user` may use the feature: switched on **and** named.
    pub fn is_allowed_user(&self, user: &str) -> bool {
        self.enabled && names_user(&self.allowed_users, user)
    }

    /// True when `user` is named on the list, whether or not the feature is
    /// enabled. Decides who reads its log lines; see [`names_user`].
    pub fn is_listed_user(&self, user: &str) -> bool {
        names_user(&self.allowed_users, user)
    }
}

/// The `cassandra_cert` section of `assets/features.json`.
///
/// Gates the Scripts -> Cassandra Cert dialog, which renews (and can roll
/// back) the keystore cert on selected Cassandra nodes and restarts them.
/// Both keys are required, as for `instance_power`: a stray `["*"]` must not
/// arm a cluster-wide restart on its own. Ships closed.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct CassandraCertFeature {
    /// Master switch. Shipped false.
    pub enabled: bool,
    /// OS usernames who may see the entry (case-insensitive). `["*"]` for
    /// everyone, empty for nobody. Shipped empty.
    pub allowed_users: Vec<String>,
    /// The SSM parameter path templates, each containing the literal
    /// `$env_domain`, which is replaced with the environment's `domain` from
    /// `accounts.json` exactly as written. Read only for their last-modified
    /// time. The same domain is always passed to `cassandra.sh -d`.
    pub parameters: Vec<String>,
    /// How long a node must stay `active` after the restart. Default 60.
    pub restart_stable_secs: u64,
    /// How long a node has to get there before it is failed. Default 300.
    pub restart_ceiling_secs: u64,
}

impl Default for CassandraCertFeature {
    fn default() -> Self {
        Self {
            enabled: false,
            allowed_users: Vec::new(),
            parameters: Vec::new(),
            restart_stable_secs: 60,
            restart_ceiling_secs: 300,
        }
    }
}

impl CassandraCertFeature {
    /// True when `user` is named on the allow-list.
    pub fn is_allowed_user(&self, user: &str) -> bool {
        user_in_list(&self.allowed_users, user)
    }

    /// True when `user` is named on the allow-list by name: what decides who
    /// reads the Cassandra log source. Unlike [`Self::is_allowed_user`],
    /// `"*"` does not match, the same rule every other gated log source
    /// follows, so a stray wildcard cannot open the cluster output to all.
    pub fn is_listed_user(&self, user: &str) -> bool {
        names_user(&self.allowed_users, user)
    }

    /// `(required, ceiling)` in seconds, clamped so the watch can succeed:
    /// at least one second of stability, and a ceiling that leaves at least
    /// 30s beyond it. A ceiling at or below the requirement could only ever
    /// fail.
    pub fn watch_secs(&self) -> (u64, u64) {
        let required = self.restart_stable_secs.max(1);
        let ceiling = self.restart_ceiling_secs.max(required + 30);
        (required, ceiling)
    }
}

/// The `agent_remediation` section of `assets/features.json`.
///
/// Gates Scripts -> On-Call -> Agent Remediation, which stops, uninstalls and
/// reinstalls the CrowdStrike and Qualys agents on the selected instances.
/// Both keys are required and `"*"` is **not** honoured: this changes live
/// hosts, so a stray wildcard must not arm it. Ships closed.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct AgentRemediationFeature {
    /// Master switch. Shipped false.
    pub enabled: bool,
    /// OS usernames who may use it (case-insensitive, trimmed). Shipped empty.
    pub allowed_users: Vec<String>,
    /// Absolute directory on each target host for the run's log and summary
    /// JSON. Empty or relative falls back to `/home/ec2-user/logs`.
    pub host_log_dir: String,
    /// Seconds one host's remediation may run. 0 uses the default (900);
    /// anything under 30 is raised to 30.
    pub ssm_timeout_secs: u64,
    /// Seconds between status checks of the SSM command. 0 uses the default
    /// (10); anything under 2 is raised to 2.
    pub poll_secs: u64,
}

impl AgentRemediationFeature {
    /// True when `user` may use the feature: switched on **and** named.
    pub fn is_allowed_user(&self, user: &str) -> bool {
        self.enabled && names_user(&self.allowed_users, user)
    }

    /// True when `user` is named on the list, whether or not the feature is
    /// enabled. Decides who reads its log lines; see [`names_user`].
    pub fn is_listed_user(&self, user: &str) -> bool {
        names_user(&self.allowed_users, user)
    }

    /// The host log directory, never empty and always absolute.
    pub fn resolved_host_log_dir(&self) -> String {
        let d = self.host_log_dir.trim().trim_end_matches('/');
        if d.starts_with('/') && d.len() > 1 {
            d.to_string()
        } else {
            "/home/ec2-user/logs".to_string()
        }
    }

    /// One host's SSM timeout in seconds: default 900, floor 30.
    pub fn resolved_ssm_timeout_secs(&self) -> u64 {
        if self.ssm_timeout_secs == 0 {
            900
        } else {
            self.ssm_timeout_secs.max(30)
        }
    }

    /// Status-check interval in seconds: default 10, floor 2.
    pub fn resolved_poll_secs(&self) -> u64 {
        if self.poll_secs == 0 {
            10
        } else {
            self.poll_secs.max(2)
        }
    }
}

/// The `resources` section of `assets/features.json`.
///
/// A **preference, not a gate**: nothing here hides or unlocks anything. The
/// Inventory resource sub-tabs are read-only describe calls, so they need no
/// allow-list; this only says which rows are worth answering first.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ResourcesFeature {
    /// Target groups whose health is fetched as soon as the list lands, ahead
    /// of whatever is on screen. Case-insensitive substring match against the
    /// target group **name**, never the ARN — an ARN carries an account id and
    /// a random suffix and would match by accident.
    ///
    /// Shipped empty, which prioritises nothing. Capped at
    /// `resources::PRIORITY_HEALTH_MAX` at the point of use, so a broad
    /// pattern cannot unbound the fill.
    pub priority_target_groups: Vec<String>,
}

/// The "Send test escalation" action, which mails a content-free coded
/// subject to the configured escalation mailbox.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct OnCallTestFeature {
    /// OS usernames allowed to see the action (case-insensitive).
    /// `["*"]` for everyone, an empty list for nobody. Shipped empty.
    pub allowed_users: Vec<String>,
}

impl OnCallTestFeature {
    /// True when `user` may see the test action.
    ///
    /// The action itself is also hidden when no recipient is configured — a
    /// visible control that cannot work invites a click and then explains
    /// nothing. That check belongs to the caller, which has the credential
    /// lookup; this gate answers only "is this user allowed".
    pub fn is_allowed_user(&self, user: &str) -> bool {
        user_in_list(&self.allowed_users, user)
    }
}

/// A hardcoded script (from `assets/features.json`) handed to allow-listed
/// users — e.g. the Ctrl+1 "re-clone the repo" script. Not editable in the
/// UI; users off the list bind their own instead.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct DefaultScript {
    pub name: String,
    /// Canonical hotkey string, e.g. "Ctrl+1". Empty for menu-only.
    pub hotkey: String,
    /// Shell body, pasted into the focused connection tab when run.
    pub body: String,
}

/// The `personal_scripts` section of `assets/features.json`.
///
/// The *personal scripts* feature ("Add Script") is available to everyone;
/// this section instead gates the git integration: users on `allowed_users`
/// are prompted once for a git personal access token, get git's credential
/// store populated by Prep Terminal (scoped to `git_host`), and receive the
/// hardcoded `default_scripts` (e.g. bound to Ctrl+1).
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct PersonalScriptsFeature {
    /// OS usernames allowed the git PAT + default scripts (case-insensitive).
    /// `["*"]` for everyone; an empty list (the shipped default) for nobody.
    pub allowed_users: Vec<String>,
    /// Host the cached PAT authenticates to (git credential store scope).
    pub git_host: String,
    /// Hardcoded scripts (with hotkeys) handed to allow-listed users.
    pub default_scripts: Vec<DefaultScript>,
}

impl Default for PersonalScriptsFeature {
    fn default() -> Self {
        Self {
            allowed_users: Vec::new(),
            git_host: default_git_host(),
            default_scripts: Vec::new(),
        }
    }
}

/// Host used for the git credential store when features.json omits one.
fn default_git_host() -> String {
    "github.com".to_string()
}

impl PersonalScriptsFeature {
    /// True when `user` gets the git PAT + credential setup + default scripts.
    pub fn is_allowed_user(&self, user: &str) -> bool {
        user_in_list(&self.allowed_users, user)
    }

    /// Host the credential store is scoped to, never empty.
    pub fn host(&self) -> String {
        let h = self.git_host.trim();
        if h.is_empty() {
            default_git_host()
        } else {
            h.to_string()
        }
    }
}

/// The `alerts` section of `assets/features.json`.
///
/// Only the allow-list lives here. The cloud id, email and API token are
/// deliberately **not** fields of this struct — this file is committed, and
/// none of the five JSM/Opsgenie credential values may ever live in it. They
/// resolve environment → Windows Credential Manager via `jsm_auth::load_auth`
/// (see that module for the target/env-var pairs).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct AlertsFeature {
    /// OS usernames allowed to see the Alerts button (case-insensitive).
    /// `["*"]` shows it to everyone; an empty list hides it from everyone.
    pub allowed_users: Vec<String>,
}

impl AlertsFeature {
    /// True when `user` may see the Alerts button.
    pub fn is_allowed_user(&self, user: &str) -> bool {
        user_in_list(&self.allowed_users, user)
    }
}

/// The `jira` section of `assets/features.json`.
///
/// Gates the **Jira Tickets** button. Like [`AlertsFeature`] it carries only
/// the allow-list — it reaches the Jira issue API with the very same
/// credentials, which resolve environment → Windows Credential Manager and
/// may never live in this committed file.
///
/// **Ships empty**, like `alerts` — the button is hidden until an admin opts
/// users in. It is not the dangerous half of the gate that earns this (the
/// feature reads and moves the caller's *own* tickets, and
/// `Features::jira_visible_for` already hides it wherever credentials do not
/// resolve); it is that a button reaching a live ticket system is an opt-in
/// on the same terms as every other feature in this file, and defaulting it
/// on for whoever happens to run the build is a decision the build should
/// not be making on an admin's behalf.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct JiraFeature {
    /// OS usernames allowed to see the Jira Tickets button (case-
    /// insensitive). `["*"]` shows it to everyone; an empty list hides it
    /// from everyone.
    pub allowed_users: Vec<String>,
    /// The Jira site, e.g. `jira.example.com` or
    /// `https://example.atlassian.net`. Blank falls back to addressing the
    /// alerts tenant by cloud id, which is what this did before the field
    /// existed.
    ///
    /// **This file is committed**, so a domain set here goes into git — the
    /// reason every other tenant-identifying Atlassian value resolves from
    /// the environment or Credential Manager instead (see `jsm_auth`). It is
    /// a field here at the maintainer's explicit request;
    /// `jira::JIRA_BASE_URL_ENV` overrides it, so a machine can point
    /// somewhere else without the value ever being committed.
    ///
    /// It exists because **the Jira site is not necessarily the alerts
    /// tenant** — an org can run Jira on its own domain while the JSM Ops
    /// alert feed lives elsewhere, and addressing the alert feed's cloud id
    /// then finds a site with none of your tickets on it.
    pub base_url: String,
}

impl JiraFeature {
    /// True when `user` may see the Jira Tickets button.
    pub fn is_allowed_user(&self, user: &str) -> bool {
        user_in_list(&self.allowed_users, user)
    }
}

/// The `reaper` section of `assets/features.json`.
///
/// Gates the unattended reaper auto-remediation. Being on this list is a
/// materially larger privilege than `alerts.allowed_users` (which only shows
/// a read-only window), so it is granted separately and ships empty.
///
/// **Single-entry by policy.** Nothing arbitrates two machines remediating
/// one alert; see `has_multiple_users`.
///
/// The JSM schedule id and the caller's Atlassian account id are **not**
/// fields here — this file is committed, and those two identifiers resolve
/// environment → Windows Credential Manager only, via
/// [`Self::resolved_schedule_id`] / [`Self::resolved_atlassian_account_id`]
/// (see `jsm_auth`).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ReaperFeature {
    /// Master switch. Off in the shipped file.
    pub enabled: bool,
    /// OS usernames permitted to remediate. `"*"` is deliberately **not**
    /// honoured here.
    pub allowed_users: Vec<String>,
    /// Substring identifying a reaper alert in `extraProperties.alertname`.
    pub alertname_contains: String,
    /// Substring identifying a reaper alert in the `App:` tag. Secondary —
    /// the tag is frequently an unrendered template or absent entirely.
    pub app_contains: String,
    /// Substring identifying a reaper alert in `message`. Last resort.
    pub message_contains: String,
    /// Timeout for the one remote `send-command`.
    pub send_command_timeout_secs: u64,
    /// Minimum gap between two remediations of the same `(fix, instance)`.
    ///
    /// Also the window in which a further alert for that pair is treated as
    /// another report of the same incident: acknowledged, but not acted on.
    pub cooldown_mins: u64,
    /// How long to wait for the alert to close, on call.
    pub stage2_on_call_mins: u64,
    /// How long to wait for the alert to close, off call.
    pub stage2_off_call_mins: u64,
    /// Feed poll interval.
    pub poll_secs: u64,
    /// Alerts pulled per poll.
    pub fetch_count: u32,
}

/// The `pingdom` section of `assets/features.json`.
///
/// Gates the pingdom watcher: acknowledge a pingdom alert the moment it is
/// seen, and escalate if it is still open `watch_mins` later.
///
/// **It has no remediation and never touches an instance.** Where reaper
/// resolves a box, sends a fix and reads a verdict, this only ever does
/// three things — acknowledge, wait, escalate — so it carries none of
/// reaper's remote-command tunables.
///
/// Its own block rather than fields under `reaper`, so the two gates are
/// independent: turning reaper off must not silently take pingdom with it,
/// and reaper's allow-list must not decide who gets pingdom.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct PingdomFeature {
    /// Master switch. Off in the shipped file.
    pub enabled: bool,
    /// OS usernames permitted to run it. `"*"` is deliberately **not**
    /// honoured, exactly as it is not for reaper: this acknowledges a live
    /// page and rings a phone with nobody watching.
    pub allowed_users: Vec<String>,
    /// Substring identifying a pingdom alert in `extraProperties.alertname`.
    pub alertname_contains: String,
    /// Substring identifying a pingdom alert in the `App:` tag. Secondary —
    /// the tag is frequently an unrendered template or absent entirely.
    pub app_contains: String,
    /// Substring identifying a pingdom alert in `message` (the alert title).
    /// The primary rule for this feed.
    pub message_contains: String,
    /// App names to look for in the alert summary. **The environment is
    /// everything after the first one that appears** — list order decides,
    /// not the summary's word order, and the match is case-insensitive.
    ///
    /// Everything after, rather than the next word, because an environment
    /// here can be more than one word (`prod one`). Empty, or none present in
    /// a given summary, falls back to the last word — which cannot see a
    /// two-word environment, and the log says when that happened so a marker
    /// can be added.
    pub environment_after: Vec<String>,
    /// How long an acknowledged alert may stay open before it escalates.
    pub watch_mins: u64,
    /// Feed poll interval.
    pub poll_secs: u64,
    /// Alerts pulled per poll.
    pub fetch_count: u32,
}

impl PingdomFeature {
    /// True when `user` is on `allowed_users`, whether or not the feature is
    /// enabled. Decides whether they see this watcher's log lines; see
    /// [`names_user`].
    pub fn is_listed_user(&self, user: &str) -> bool {
        names_user(&self.allowed_users, user)
    }

    /// True when `user` may run the watcher. Like [`ReaperFeature`] and
    /// unlike every other gate in this file, `"*"` does not match.
    pub fn is_allowed_user(&self, user: &str) -> bool {
        self.enabled && names_user(&self.allowed_users, user)
    }

    /// True when the list names more than one user. The caller warns: two
    /// machines watching one feed both acknowledge and both escalate, and
    /// nothing arbitrates between them.
    pub fn has_multiple_users(&self) -> bool {
        self.allowed_users
            .iter()
            .filter(|a| !a.trim().is_empty())
            .count()
            > 1
    }

    /// The JSM schedule id and Atlassian account id, resolved exactly as
    /// reaper resolves them: environment, then Windows Credential Manager,
    /// and stopping there. `assets/features.json` is committed, so it is
    /// never a source for either.
    pub fn resolved_schedule_id(&self) -> String {
        crate::jsm_auth::resolve_id(
            crate::jsm_auth::SCHEDULE_ID_ENV,
            crate::jsm_auth::SCHEDULE_ID_TARGET,
            "",
        )
    }

    pub fn resolved_atlassian_account_id(&self) -> String {
        crate::jsm_auth::resolve_id(
            crate::jsm_auth::ATLASSIAN_ACCOUNT_ID_ENV,
            crate::jsm_auth::ATLASSIAN_ACCOUNT_ID_TARGET,
            "",
        )
    }

    /// Ten minutes by default. Zero means the default, never "escalate at
    /// once" -- a missing section deserializes every tunable to zero, and
    /// that must not turn into a phone call the instant an alert lands.
    pub fn watch_window(&self) -> std::time::Duration {
        std::time::Duration::from_secs(60 * if self.watch_mins == 0 { 10 } else { self.watch_mins })
    }

    pub fn poll_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(if self.poll_secs == 0 { 30 } else { self.poll_secs })
    }

    pub fn alerts_per_poll(&self) -> u32 {
        if self.fetch_count == 0 {
            10
        } else {
            self.fetch_count
        }
    }
}

/// True when `user` is named on `allowed_users`, **regardless of whether the
/// feature is enabled**.
///
/// Distinct from each watcher's `is_allowed_user`, which also requires
/// `enabled` because it answers "may this run". This answers "is this
/// person one of the people this feature is for", which is what decides
/// whether they see its log lines. A user on the list with the feature
/// switched off still sees the startup line saying it is switched off —
/// that line is the whole diagnosis when a watcher looks dead, and hiding
/// it from the person the feature belongs to is how three dark states that
/// all wrote nothing cost five rounds of guessing.
///
/// `"*"` is not honoured, exactly as it is not by the watchers' own gates.
fn names_user(allowed: &[String], user: &str) -> bool {
    let u = user.trim();
    if u.is_empty() {
        return false;
    }
    allowed
        .iter()
        .any(|a| a.trim() != "*" && a.trim().eq_ignore_ascii_case(u))
}

/// The `unhealthy_host` section of `assets/features.json`.
///
/// Gates the unhealthy-host watcher: acknowledge an application
/// `UnHealthyHostCount` alert, terminate the unhealthy instance if the alert
/// has not cleared after `ack_wait_mins`, and escalate if it is still open
/// `after_terminate_mins` later. A Vault target group — one whose name
/// contains `vault_tg_contains` — gets a second terminate when neither of
/// its two instances is healthy, `vault_retry_mins` after the first.
///
/// **This terminates instances.** Ships closed on both gates, like `reaper`
/// and `pingdom`, and `"*"` is not honoured on the allow-list.
///
/// Its own block rather than fields under `reaper` for the reason pingdom
/// has one: the watchers share a feed and nothing else.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct UnhealthyHostFeature {
    /// Master switch. Off in the shipped file.
    pub enabled: bool,
    /// OS usernames permitted to run it. `"*"` is deliberately **not**
    /// honoured: this acknowledges a live page, terminates an instance and
    /// rings a phone with nobody watching.
    pub allowed_users: Vec<String>,
    /// Substring identifying one of these alerts in `extraProperties.alertname`.
    pub alertname_contains: String,
    /// Substring identifying one in the `App:` tag. Secondary.
    pub app_contains: String,
    /// Substring identifying one in `message` (the alert title). The primary
    /// rule for this feed; shipped `UnHealthyHostCount`.
    pub message_contains: String,
    /// The apps this watcher may act on, as substrings of the **alert title**
    /// (`message`). **ANDed** with the three `*_contains` rules above, which
    /// together answer "is this an UnHealthyHostCount alert" — this answers
    /// "is it one of ours". OR-ing it in would widen the net, which is the
    /// opposite of what it is for.
    ///
    /// Distinct from [`Self::app_contains`], which reads the `App:` **tag**
    /// rather than the title, and is measurably unreliable on this feed.
    ///
    /// **Empty matches nothing, and the watcher stays dark**: without this
    /// rule the shipped `message_contains` claims every `UnHealthyHostCount`
    /// alert on the feed, and acting on an app nobody named means
    /// acknowledging somebody else's page and terminating their instance. A
    /// blank entry matches nothing too — an empty string is a substring of
    /// everything, which would silently restore exactly that.
    pub title_app_names: Vec<String>,
    /// Substring of the target group NAME that marks a Vault group, matched
    /// case-insensitively. Blank disables the Vault rule.
    pub vault_tg_contains: String,
    /// Minutes between the acknowledge and the first health check.
    pub ack_wait_mins: u64,
    /// Minutes to wait for the alert to clear after a terminate (or after a
    /// check that terminated nothing) before escalating.
    pub after_terminate_mins: u64,
    /// Minutes, **from the acknowledge**, to wait for the alert to clear after
    /// an ASG instance refresh was attempted before escalating.
    pub after_refresh_mins: u64,
    /// Minutes to wait after terminating one of two unhealthy Vault instances
    /// before re-reading health.
    pub vault_retry_mins: u64,
    /// A second alert for the same target group within this many minutes is
    /// the insurance case: not acknowledged, nothing done, a notification.
    pub insurance_window_mins: u64,
    /// Feed poll interval.
    pub poll_secs: u64,
    /// Alerts pulled per poll.
    pub fetch_count: u32,
}

impl UnhealthyHostFeature {
    /// True when `user` is on `allowed_users`, whether or not the feature is
    /// enabled. Decides whether they see this watcher's log lines; see
    /// [`names_user`].
    pub fn is_listed_user(&self, user: &str) -> bool {
        names_user(&self.allowed_users, user)
    }

    /// True when `user` may run the watcher. Like [`PingdomFeature`], `"*"`
    /// does not match.
    pub fn is_allowed_user(&self, user: &str) -> bool {
        self.enabled && names_user(&self.allowed_users, user)
    }

    /// True when `title_app_names` names at least one app.
    ///
    /// Blank entries do not count, matching [`crate::unhealthy_host::identifies`],
    /// which refuses a blank needle: a list holding only `""` names nobody and
    /// would otherwise arm the watcher while matching nothing.
    pub fn names_any_app(&self) -> bool {
        self.title_app_names.iter().any(|a| !a.trim().is_empty())
    }

    /// True when the list names more than one user. Two machines watching
    /// one feed would both acknowledge and both terminate.
    pub fn has_multiple_users(&self) -> bool {
        self.allowed_users
            .iter()
            .filter(|a| !a.trim().is_empty())
            .count()
            > 1
    }

    pub fn resolved_schedule_id(&self) -> String {
        crate::jsm_auth::resolve_id(
            crate::jsm_auth::SCHEDULE_ID_ENV,
            crate::jsm_auth::SCHEDULE_ID_TARGET,
            "",
        )
    }

    pub fn resolved_atlassian_account_id(&self) -> String {
        crate::jsm_auth::resolve_id(
            crate::jsm_auth::ATLASSIAN_ACCOUNT_ID_ENV,
            crate::jsm_auth::ATLASSIAN_ACCOUNT_ID_TARGET,
            "",
        )
    }

    /// Zero means the default, never "at once": a missing section
    /// deserializes every tunable to zero, and that must not become a
    /// terminate the instant an alert lands.
    fn mins_or(value: u64, default: u64) -> std::time::Duration {
        std::time::Duration::from_secs(60 * if value == 0 { default } else { value })
    }

    pub fn ack_wait(&self) -> std::time::Duration {
        Self::mins_or(self.ack_wait_mins, 7)
    }

    pub fn after_terminate(&self) -> std::time::Duration {
        Self::mins_or(self.after_terminate_mins, 10)
    }

    pub fn after_refresh(&self) -> std::time::Duration {
        Self::mins_or(self.after_refresh_mins, 20)
    }

    pub fn vault_retry(&self) -> std::time::Duration {
        Self::mins_or(self.vault_retry_mins, 7)
    }

    pub fn insurance_window(&self) -> std::time::Duration {
        Self::mins_or(self.insurance_window_mins, 60)
    }

    pub fn poll_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(if self.poll_secs == 0 { 30 } else { self.poll_secs })
    }

    pub fn alerts_per_poll(&self) -> u32 {
        if self.fetch_count == 0 {
            10
        } else {
            self.fetch_count
        }
    }
}

/// The `instance_age` section of `assets/features.json`.
///
/// Gates the instance-age watcher: acknowledge an instance-age alert, resolve
/// the named instance to its auto scaling group, confirm the group has not
/// already lost an instance inside `recent_terminate_hours` and that every
/// *other* member is healthy, then terminate it so the ASG replaces it.
/// Anything that cannot be confirmed escalates instead.
///
/// Ships disabled with an empty allow-list and an empty `applications`, and
/// needs all three, so a stray `["*"]` cannot arm live terminates for a site.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct InstanceAgeFeature {
    /// Master switch. Off in the shipped file.
    pub enabled: bool,
    /// OS usernames permitted to run it. `"*"` is deliberately **not**
    /// honoured: this acknowledges a live page, terminates an instance and
    /// rings a phone with nobody watching.
    pub allowed_users: Vec<String>,
    /// Substring identifying one of these alerts in `extraProperties.alertname`.
    pub alertname_contains: String,
    /// Substring identifying one in the `App:` tag. Secondary, and measurably
    /// unreliable on this feed.
    pub app_contains: String,
    /// Substring identifying one in `message` (the alert title).
    pub message_contains: String,
    /// The applications this watcher may act on, as substrings of the
    /// `Application:` line parsed out of the alert **description**.
    ///
    /// **ANDed** with the three `*_contains` rules above, which together
    /// answer "is this an instance-age alert" — this answers "is it one of
    /// ours". Empty matches nothing and the watcher stays dark; a blank entry
    /// matches nothing too, since an empty string is a substring of
    /// everything and one stray `""` would silently restore "act on every app
    /// on the feed".
    pub applications: Vec<String>,
    /// Substring marking a Vault group, matched case-insensitively against
    /// the ASG's own name and every target group attached to it. Blank
    /// disables the Vault waiver.
    pub vault_name_contains: String,
    /// A termination in the group inside this many hours refuses the alert.
    pub recent_terminate_hours: u64,
    /// How long an alert waiting on the health gate is retried before it
    /// escalates once and stops.
    pub retry_window_mins: u64,
    /// Feed poll interval.
    pub poll_secs: u64,
    /// Alerts pulled per poll.
    pub fetch_count: u32,
}

impl InstanceAgeFeature {
    /// True when `user` is on `allowed_users`, whether or not the feature is
    /// enabled. Decides whether they see this watcher's log lines.
    pub fn is_listed_user(&self, user: &str) -> bool {
        names_user(&self.allowed_users, user)
    }

    /// True when `user` may run the watcher. Like every other watcher here,
    /// `"*"` does not match.
    pub fn is_allowed_user(&self, user: &str) -> bool {
        self.enabled && names_user(&self.allowed_users, user)
    }

    /// True when `applications` names at least one app. Blank entries do not
    /// count, matching `instance_age::names_an_app`, which refuses a blank
    /// needle.
    pub fn names_any_app(&self) -> bool {
        self.applications.iter().any(|a| !a.trim().is_empty())
    }

    /// True when the list names more than one user. Two machines watching one
    /// feed would both acknowledge and both terminate.
    pub fn has_multiple_users(&self) -> bool {
        self.allowed_users
            .iter()
            .filter(|a| !a.trim().is_empty())
            .count()
            > 1
    }

    pub fn resolved_schedule_id(&self) -> String {
        crate::jsm_auth::resolve_id(
            crate::jsm_auth::SCHEDULE_ID_ENV,
            crate::jsm_auth::SCHEDULE_ID_TARGET,
            "",
        )
    }

    pub fn resolved_atlassian_account_id(&self) -> String {
        crate::jsm_auth::resolve_id(
            crate::jsm_auth::ATLASSIAN_ACCOUNT_ID_ENV,
            crate::jsm_auth::ATLASSIAN_ACCOUNT_ID_TARGET,
            "",
        )
    }

    /// Zero means the default, never "at once": a missing section
    /// deserializes every tunable to zero, and that must not become a
    /// terminate the instant an alert lands.
    fn mins_or(value: u64, default: u64) -> std::time::Duration {
        std::time::Duration::from_secs(60 * if value == 0 { default } else { value })
    }

    pub fn retry_window(&self) -> std::time::Duration {
        Self::mins_or(self.retry_window_mins, 20)
    }

    /// Same "zero means the default" rule, in hours.
    pub fn recent_terminate_window(&self) -> std::time::Duration {
        let hours = if self.recent_terminate_hours == 0 {
            24
        } else {
            self.recent_terminate_hours
        };
        std::time::Duration::from_secs(60 * 60 * hours)
    }

    pub fn poll_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(if self.poll_secs == 0 { 30 } else { self.poll_secs })
    }

    pub fn alerts_per_poll(&self) -> u32 {
        if self.fetch_count == 0 {
            10
        } else {
            self.fetch_count
        }
    }
}

/// The `grafana` section of `assets/features.json`.
///
/// Gates the Grafana watcher: acknowledge a `Grafana-Missing-*-Info` alert,
/// terminate the instance it names (the Grafana ASG is always min 1 / max 1,
/// so there is no health gate), wait for the replacement to be fully running,
/// then escalate once if the alert is still open `settle_mins` later.
///
/// Ships disabled with an empty allow-list, and needs both, so a stray `["*"]`
/// cannot arm live terminates for a site.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct GrafanaFeature {
    /// Master switch. Off in the shipped file.
    pub enabled: bool,
    /// OS usernames permitted to run it. `"*"` is deliberately **not**
    /// honoured: this acknowledges a live page, terminates an instance and
    /// rings a phone with nobody watching.
    pub allowed_users: Vec<String>,
    /// Case-insensitive substrings of the alert **title** (`message`). Any
    /// one matching claims the alert. **A blank entry matches nothing**: an
    /// empty string is a substring of everything, and one stray `""` would
    /// silently restore "terminate on every alert on the feed".
    pub title_contains: Vec<String>,
    /// Minutes, counted from the moment the replacement is fully running,
    /// after which a still-open alert escalates.
    pub settle_mins: u64,
    /// Minutes, counted from the terminate, after which a replacement that
    /// never became ready escalates anyway. Without it a failed launch would
    /// never start the settle timer and nothing would ever page.
    pub replacement_ceiling_mins: u64,
    /// Feed poll interval.
    pub poll_secs: u64,
    /// Alerts pulled per poll.
    pub fetch_count: u32,
}

impl GrafanaFeature {
    /// True when `user` is on `allowed_users`, whether or not the feature is
    /// enabled. Decides whether they see this watcher's log lines.
    pub fn is_listed_user(&self, user: &str) -> bool {
        names_user(&self.allowed_users, user)
    }

    /// True when `user` may run the watcher. `"*"` does not match.
    pub fn is_allowed_user(&self, user: &str) -> bool {
        self.enabled && names_user(&self.allowed_users, user)
    }

    /// True when `title_contains` names at least one non-blank title.
    pub fn names_any_title(&self) -> bool {
        self.title_contains.iter().any(|t| !t.trim().is_empty())
    }

    /// True when the list names more than one user. Two machines watching one
    /// feed would both acknowledge and both terminate.
    pub fn has_multiple_users(&self) -> bool {
        self.allowed_users
            .iter()
            .filter(|a| !a.trim().is_empty())
            .count()
            > 1
    }

    fn mins_or(value: u64, default: u64) -> std::time::Duration {
        std::time::Duration::from_secs(60 * if value == 0 { default } else { value })
    }

    /// How long a still-open alert is given once the replacement is running.
    pub fn settle_window(&self) -> std::time::Duration {
        Self::mins_or(self.settle_mins, 12)
    }

    /// How long a replacement is given to become ready before escalating.
    pub fn replacement_ceiling(&self) -> std::time::Duration {
        Self::mins_or(self.replacement_ceiling_mins, 25)
    }

    pub fn poll_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(if self.poll_secs == 0 { 30 } else { self.poll_secs })
    }

    pub fn alerts_per_poll(&self) -> u32 {
        if self.fetch_count == 0 {
            10
        } else {
            self.fetch_count
        }
    }
}

/// The `node_exporter_fix` section of `assets/features.json`.
///
/// Gates the node-exporter watcher for `Cassandra-Missing-Node-Exporter-Info`
/// alerts. Ships disabled with an empty allow-list and needs both; `"*"` is
/// deliberately not honoured.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct NodeExporterFixFeature {
    /// Master switch. Off in the shipped file.
    pub enabled: bool,
    /// OS usernames permitted to run it. `"*"` is NOT honoured.
    pub allowed_users: Vec<String>,
    /// Case-insensitive substrings of the alert title. Blank matches nothing.
    pub title_contains: Vec<String>,
    /// Application names whose nodes get a refresh.
    pub refresh_applications: Vec<String>,
    /// MMODAL_ENV values (trimmed, case-insensitive) the watcher may act on.
    /// EMPTY = handle nothing (fail closed); a blank entry names nothing. An
    /// alert from any other environment is left completely alone: not
    /// acknowledged, not counted, not claimed.
    pub allowed_environments: Vec<String>,
    pub batch_size: usize,
    pub settle_mins: u64,
    pub occurrence_window_mins: u64,
    pub max_occurrences: usize,
    pub refresh_max_occurrences: usize,
    pub refresh_ceiling_mins: u64,
    pub metrics_fresh_mins: u64,
    pub node_exporter_version: String,
    pub poll_secs: u64,
    pub fetch_count: u32,
    /// OS usernames whose playbook batches may fall back to the Ansible
    /// vault password in Windows Credential Manager (`ec2_manager/ansible_<ENV>`,
    /// or `ANSIBLE_VAULT_PASSWORD_<ENV>`) when the Fix Missing Agent Info
    /// "Ansible vault password" box is blank. Everyone else must use the box.
    /// `"*"` is NOT honoured; a blank entry names nobody. Ships `[]`. Never
    /// mentioned anywhere the app shows.
    pub windows_credential_users: Vec<String>,
}

impl Default for NodeExporterFixFeature {
    fn default() -> Self {
        Self {
            enabled: false,
            allowed_users: Vec::new(),
            title_contains: Vec::new(),
            refresh_applications: Vec::new(),
            allowed_environments: Vec::new(),
            batch_size: 5,
            settle_mins: 12,
            occurrence_window_mins: 1440,
            max_occurrences: 2,
            refresh_max_occurrences: 1,
            refresh_ceiling_mins: 45,
            metrics_fresh_mins: 10,
            node_exporter_version: "1.6.1".to_string(),
            poll_secs: 30,
            fetch_count: 10,
            windows_credential_users: Vec::new(),
        }
    }
}

impl NodeExporterFixFeature {
    /// True when `user` is on `allowed_users`, enabled or not.
    pub fn is_listed_user(&self, user: &str) -> bool {
        names_user(&self.allowed_users, user)
    }

    /// True when `user` may run the watcher. `"*"` does not match.
    pub fn is_allowed_user(&self, user: &str) -> bool {
        self.enabled && names_user(&self.allowed_users, user)
    }
}

/// The `disk_grow` section of `assets/features.json`.
///
/// Gates the disk-utilization watcher: on call only, it acknowledges a disk
/// alert, grows the volume, and waits for the space to become usable.
///
/// Ships disabled with an empty allow-list, and needs both, so a stray `["*"]`
/// cannot arm live volume changes for a site.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct DiskGrowFeature {
    /// Master switch. Off in the shipped file.
    pub enabled: bool,
    /// OS usernames permitted to run it. `"*"` is deliberately **not**
    /// honoured: this acknowledges a live page and changes live volumes.
    pub allowed_users: Vec<String>,
    /// Environments (`MMODAL_ENV`, case-insensitive) the watcher leaves
    /// alone. A blank entry excludes nothing. While any exclusion is
    /// configured, an alert whose environment cannot be read (blank, or an
    /// unrendered `{{…}}`/`%…%` template; see
    /// `disk_grow::environment_unreadable`) is left alone too: it might be
    /// an excluded one. It is logged once and keeps ringing for a human.
    pub excluded_environments: Vec<String>,
    /// Words (case-insensitive) in an alert's title that mean "compress the
    /// logs but never grow the volume", e.g. `["reaper"]`. For such an alert
    /// the watcher acknowledges, gzips old logs, then waits
    /// `no_grow_wait_mins` for the alert to close and escalates if it has
    /// not. A blank entry matches nothing.
    pub no_grow_title_words: Vec<String>,
    /// Minutes a no-grow alert is given to close after the logs are
    /// compressed (default 12).
    pub no_grow_wait_mins: u64,
    /// Minutes after a fix starts during which a new alert for the same
    /// instance is left alone, not even acknowledged: no gzip, no grow, no escalation
    /// (default 1440 = 24 hours).
    pub cooldown_mins: u64,
    /// Mounts that count as data filesystems on an instance with more than
    /// one data volume (default `["/data", "/data2"]`).
    pub data_mounts: Vec<String>,
    /// With more than one data volume, a filesystem is grown only when its
    /// use is ABOVE this percent (default 79).
    pub grow_above_pct: u32,
    /// Feed poll interval.
    pub poll_secs: u64,
    /// Alerts pulled per poll.
    pub fetch_count: u32,
    /// Minutes to wait for the grown space to become usable.
    pub usable_wait_mins: u64,
    /// Minutes after which the optimizing watch stops with a warning (no
    /// escalation: the grow itself succeeded).
    pub optimize_ceiling_mins: u64,
}

impl DiskGrowFeature {
    /// True when `user` is on `allowed_users`, whether or not the feature is
    /// enabled. Decides whether they see this watcher's log lines.
    pub fn is_listed_user(&self, user: &str) -> bool {
        names_user(&self.allowed_users, user)
    }

    /// True when `user` may run the watcher. `"*"` does not match.
    pub fn is_allowed_user(&self, user: &str) -> bool {
        self.enabled && names_user(&self.allowed_users, user)
    }

    /// True when the list names more than one user. Two machines watching one
    /// feed would both acknowledge and both grow.
    pub fn has_multiple_users(&self) -> bool {
        self.allowed_users
            .iter()
            .filter(|a| !a.trim().is_empty())
            .count()
            > 1
    }

    /// True when `environment` is excluded. Case-insensitive, trimmed; a
    /// blank entry (or a blank environment) excludes nothing.
    pub fn excludes(&self, environment: &str) -> bool {
        let env = environment.trim();
        !env.is_empty()
            && self
                .excluded_environments
                .iter()
                .any(|e| !e.trim().is_empty() && e.trim().eq_ignore_ascii_case(env))
    }

    /// True when at least one non-blank environment is excluded.
    pub fn names_any_exclusion(&self) -> bool {
        self.excluded_environments.iter().any(|e| !e.trim().is_empty())
    }

    fn mins_or(value: u64, default: u64) -> std::time::Duration {
        std::time::Duration::from_secs(60 * if value == 0 { default } else { value })
    }

    pub fn poll_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(if self.poll_secs == 0 { 30 } else { self.poll_secs })
    }

    pub fn alerts_per_poll(&self) -> u32 {
        if self.fetch_count == 0 {
            10
        } else {
            self.fetch_count
        }
    }

    /// True when the alert title names an app whose volume is never grown.
    pub fn no_grow(&self, title: &str) -> bool {
        let title = title.to_ascii_lowercase();
        self.no_grow_title_words
            .iter()
            .map(|w| w.trim().to_ascii_lowercase())
            .any(|w| !w.is_empty() && title.contains(&w))
    }

    /// The per-instance cooldown after a fix starts (default 24 hours).
    pub fn cooldown(&self) -> std::time::Duration {
        Self::mins_or(self.cooldown_mins, 24 * 60)
    }

    /// The data mounts (blank entries dropped; default `/data`, `/data2`).
    pub fn data_mounts(&self) -> Vec<String> {
        let v: Vec<String> = self
            .data_mounts
            .iter()
            .map(|m| m.trim().to_string())
            .filter(|m| !m.is_empty())
            .collect();
        if v.is_empty() {
            crate::disk_grow::DEFAULT_DATA_MOUNTS.iter().map(|m| m.to_string()).collect()
        } else {
            v
        }
    }

    /// Use percent a data filesystem must exceed to be grown (default 79).
    pub fn grow_above(&self) -> u32 {
        if self.grow_above_pct == 0 || self.grow_above_pct >= 100 {
            crate::disk_grow::DEFAULT_GROW_ABOVE_PCT
        } else {
            self.grow_above_pct
        }
    }

    /// How long a no-grow alert is given to close (default 12 min).
    pub fn no_grow_wait(&self) -> std::time::Duration {
        Self::mins_or(self.no_grow_wait_mins, 12)
    }

    /// How long the grown space is given to become usable (default 15 min).
    pub fn usable_wait(&self) -> std::time::Duration {
        Self::mins_or(self.usable_wait_mins, 15)
    }

    /// After this the optimizing watch stops with a warning (default 12 h).
    pub fn optimize_ceiling(&self) -> std::time::Duration {
        Self::mins_or(self.optimize_ceiling_mins, 12 * 60)
    }
}

impl ReaperFeature {
    /// True when `user` is on `allowed_users`, whether or not the feature is
    /// enabled. Decides whether they see this watcher's log lines; see
    /// [`names_user`].
    pub fn is_listed_user(&self, user: &str) -> bool {
        names_user(&self.allowed_users, user)
    }

    /// True when `user` may remediate. Unlike every other gate in this file,
    /// `"*"` does not match: a site-wide wildcard must not silently authorise
    /// unattended `compose down` on production.
    pub fn is_allowed_user(&self, user: &str) -> bool {
        // Reaper's `enabled` check lives in `Features::reaper_enabled_for`,
        // not here, so this already means exactly "on the list".
        names_user(&self.allowed_users, user)
    }

    /// True when the list names more than one user — the caller logs a
    /// warning, since the race this creates is invisible in normal operation.
    pub fn has_multiple_users(&self) -> bool {
        self.allowed_users
            .iter()
            .filter(|a| !a.trim().is_empty())
            .count()
            > 1
    }

    /// The JSM schedule id, resolved environment → Windows Credential
    /// Manager, and stopping there — `assets/features.json` is committed, so
    /// it is never a source. Blank when unconfigured, which the on-call
    /// lookup reports as an error rather than as "not on call".
    pub fn resolved_schedule_id(&self) -> String {
        crate::jsm_auth::resolve_id(
            crate::jsm_auth::SCHEDULE_ID_ENV,
            crate::jsm_auth::SCHEDULE_ID_TARGET,
            "",
        )
    }

    /// The **Atlassian** account id — the identity matched against the JSM
    /// on-call response. Unrelated to any AWS account id, which is what
    /// `account` means everywhere else in this codebase. Same
    /// environment-then-Credential-Manager-only resolution as
    /// [`Self::resolved_schedule_id`].
    pub fn resolved_atlassian_account_id(&self) -> String {
        crate::jsm_auth::resolve_id(
            crate::jsm_auth::ATLASSIAN_ACCOUNT_ID_ENV,
            crate::jsm_auth::ATLASSIAN_ACCOUNT_ID_TARGET,
            "",
        )
    }

    /// Effective values for the tunables, so a zero in features.json (or a
    /// missing section) means "the default" rather than "never wait".
    pub fn poll_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(if self.poll_secs == 0 {
            30
        } else {
            self.poll_secs
        })
    }
    pub fn send_command_timeout(&self) -> std::time::Duration {
        std::time::Duration::from_secs(if self.send_command_timeout_secs == 0 {
            90
        } else {
            self.send_command_timeout_secs
        })
    }
    /// Two minutes by default.
    ///
    /// It is the window in which a further alert for the same
    /// `(fix, instance)` counts as another report of the incident already
    /// being worked — acknowledged, not acted on. Two alerts a minute apart
    /// are one outage; a fresh one several minutes later is a fresh problem
    /// and gets a fresh fix.
    pub fn cooldown(&self) -> std::time::Duration {
        std::time::Duration::from_secs(
            60 * if self.cooldown_mins == 0 {
                2
            } else {
                self.cooldown_mins
            },
        )
    }
    pub fn alerts_per_poll(&self) -> u32 {
        if self.fetch_count == 0 {
            10
        } else {
            self.fetch_count
        }
    }
    /// Stage-2 window. Longer on call, because there the timeout triggers
    /// phone calls; off call it is one quiet message and telling the user
    /// sooner costs nothing.
    pub fn stage2_window(&self, on_call: bool) -> std::time::Duration {
        let mins = if on_call {
            if self.stage2_on_call_mins == 0 {
                15
            } else {
                self.stage2_on_call_mins
            }
        } else if self.stage2_off_call_mins == 0 {
            10
        } else {
            self.stage2_off_call_mins
        };
        std::time::Duration::from_secs(60 * mins)
    }
}

/// The OS username of the person running the app, **asked of the operating
/// system, never of the environment**.
///
/// Every `allowed_users` gate in this app compares against this one string,
/// so whatever can set it can turn on every feature those lists guard. It
/// used to read `%USERNAME%` / `$USER`, which any user can set for a single
/// launch — `set USERNAME=someone-on-the-list` armed the alert watchers, the
/// Jira button and the remediation controls, and the `gates:` line then
/// dutifully reported the spoofed name as though it were a fact.
///
/// So Windows asks `GetUserNameW` and Unix reads the effective uid out of
/// `/proc/self/status` and resolves it through `/etc/passwd`. Neither answer
/// comes from anything the user launching the process can set.
///
/// **A name that cannot be determined is empty, and empty matches no list**
/// (`user_in_list` and `names_user` both refuse it), so failure closes every
/// gate rather than opening one. The startup `gates:` line prints
/// `(unknown!)` in that case, which is the signal to look here.
pub fn current_os_user() -> String {
    os_account_name().unwrap_or_default().trim().to_string()
}

/// The account name from the OS itself. `None` when it cannot be determined.
#[cfg(target_os = "windows")]
fn os_account_name() -> Option<String> {
    use windows_sys::Win32::System::WindowsProgramming::GetUserNameW;

    // UNLEN + 1. The call writes the length back, including the NUL.
    let mut buf = [0u16; 257];
    let mut len: u32 = buf.len() as u32;
    // SAFETY: `buf` is `len` u16s long and the call writes at most that many,
    // reporting back how many it used.
    let ok = unsafe { GetUserNameW(buf.as_mut_ptr(), &mut len) };
    if ok == 0 || len == 0 {
        return None;
    }
    // `len` counts the trailing NUL.
    let name = String::from_utf16_lossy(&buf[..(len as usize).saturating_sub(1)]);
    let name = name.trim().to_string();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

/// The account name from the OS itself. `None` when it cannot be determined.
///
/// Two plain files rather than a `libc` dependency for one lookup: the
/// effective uid is the third field of `/proc/self/status`'s `Uid:` line, and
/// `/etc/passwd` maps it to a name. Linux here is the development build —
/// this app ships on Windows — but it must not be spoofable either, or a
/// rule proved on one platform is untrue on the other.
#[cfg(not(target_os = "windows"))]
fn os_account_name() -> Option<String> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let uid = status.lines().find_map(|l| {
        // `Uid:\t<real>\t<effective>\t<saved>\t<fs>` — the EFFECTIVE uid
        // is what the kernel checks, so it is what this must report.
        let rest = l.strip_prefix("Uid:")?;
        rest.split_whitespace().nth(1).map(str::to_string)
    })?;
    let passwd = std::fs::read_to_string("/etc/passwd").ok()?;
    passwd.lines().find_map(|line| {
        let mut f = line.split(':');
        let name = f.next()?;
        let _password = f.next()?;
        if f.next()? != uid {
            return None;
        }
        let name = name.trim();
        (!name.is_empty()).then(|| name.to_string())
    })
}

/// Config for the post-create Outlook access email (see
/// `assets/scripts/send_access_email.ps1`). The encryption values are
/// discovered per-tenant with `outlook_verification.ps1` and pasted here.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct AccessEmailConfig {
    /// Master switch. When false the GUI never launches the email.
    pub enabled: bool,
    /// Run `send_access_email.ps1` automatically once a create finishes with a
    /// saved PEM, instead of only offering the "Send Email Command" menu.
    /// Defaults to true — this is a convenience, not a privilege gate, so it
    /// does not follow the fail-closed pattern the `allowed_users` lists use.
    /// Set false to leave the menu as the only route.
    pub auto_run: bool,
    /// The organization's own mail domains, e.g. `["xyz.com", "old-xyz.com"]`.
    /// A resolved recipient's address must sit in one of them before anything
    /// is sent unattended: Outlook's `Resolve()` also matches the local
    /// Contacts folder and the autocomplete cache, so a stale personal entry
    /// for the same name would otherwise be mailed a private key.
    ///
    /// Staff routinely have mail on more than one domain (after a merger or a
    /// rebrand), and the Windows/AD domain is often a third, unrelated name —
    /// so this is a list, not the machine's domain.
    ///
    /// Accepts a JSON array, a single string, or a comma-separated string, and
    /// the older `email_domain` spelling. Empty disables the check.
    #[serde(alias = "email_domain", deserialize_with = "string_or_list")]
    pub email_domains: Vec<String>,
    /// Shape the recipient's address must have, checked against the username
    /// before anything is sent unattended. `"flast"` means first initial +
    /// surname with an optional numeric suffix, so `john.smith` accepts
    /// `jsmith@` or `jsmith2@` but not `johnsmith@`. Blank disables the check.
    ///
    /// This catches what the domain check cannot: an in-domain address that
    /// simply belongs to a different person with a similar name.
    pub email_local_format: String,
    /// Optional local-part markers accepted *alongside* the bare stem, e.g.
    /// `[".cw"]` so `test.user` matches `tuser@` **and** `tuser.cw@`.
    ///
    /// Sites that mark a class of staff in the address itself (contractors,
    /// contingent workers) would otherwise fail the shape check and never
    /// send. The list is also probed: `expected_email_locals` emits the bare
    /// and the suffixed form at each numeric rank, so the mailbox is *found*
    /// by address rather than falling back to display-name resolution.
    ///
    /// Taken literally rather than assuming a dot, so `-contractor` or `_ext`
    /// work without a code change. Accepts a JSON array, a single string, or a
    /// comma-separated string. Empty leaves the check exactly as it was: the
    /// stem plus an optional number.
    #[serde(deserialize_with = "string_or_list_lower")]
    pub email_local_suffixes: Vec<String>,
    /// Highest numeric suffix to probe when looking for the mailbox, e.g. 20
    /// tries `jsmith`, `jsmith2` … `jsmith20`. People who share a surname get a
    /// number, and there is no way to know in advance which one — so the script
    /// resolves each candidate address and requires exactly one real match.
    /// Below 2 probes only the bare stem.
    ///
    /// Set high enough to cover the real range: a `dli15@` turned up in
    /// practice, and a suffix beyond this silently falls back to resolving the
    /// display name, which cannot detect duplicates. The cost is one address
    /// lookup per candidate per domain, all local MAPI calls.
    pub email_local_max_suffix: u32,
    /// RMS/IRM template GUID to apply for encryption (tenant-specific).
    /// Empty disables the template path.
    pub encrypt_template_guid: String,
    /// `MailItem.Permission` value to set (e.g. 3 for the discovered
    /// template, 2 = Do Not Forward). 0 = don't set via Permission.
    pub encrypt_permission: i64,
    /// `MailItem.PermissionService` value (1 = olWindows). Required
    /// alongside a template GUID for headless encryption. 0 = don't set.
    pub encrypt_permission_service: i64,
    /// S/MIME security flag (MAPI 0x6E010003): 1 = encrypt contents.
    /// 0 = not used. Only relevant when there's no template GUID.
    pub encrypt_smime_flag: i64,
    /// Quick Access Toolbar Encrypt shortcut for the visible fallback
    /// path (SendKeys syntax; Alt+6 = "%6").
    pub encrypt_sendkeys: String,
}

impl Default for AccessEmailConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_run: true,
            email_domains: Vec::new(),
            email_local_format: String::new(),
            email_local_suffixes: Vec::new(),
            email_local_max_suffix: 20,
            encrypt_template_guid: String::new(),
            encrypt_permission: 0,
            encrypt_permission_service: 0,
            encrypt_smime_flag: 0,
            encrypt_sendkeys: "%6".to_string(),
        }
    }
}

/// Built-in never-delete list (system / critical accounts).
fn default_protected_users() -> Vec<String> {
    [
        "root",
        "ec2-user",
        "ssm-user",
        "ssm-agent",
        "ubuntu",
        "centos",
        "admin",
        "sshd",
        "nobody",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

impl Default for Features {
    fn default() -> Self {
        Self {
            allow_delete_user: false,
            primary_bastion_filter: "bastion".to_string(),
            secondary_bastion_filter: "bastion".to_string(),
            protected_users: default_protected_users(),
            alerts: AlertsFeature::default(),
            // Derived Default: an empty allow-list, which is both what the
            // shipped file says and the fail-closed state a malformed
            // features.json must land in.
            jira: JiraFeature::default(),
            personal_scripts: PersonalScriptsFeature::default(),
            vault_iam: VaultIamFeature::default(),
            vault_health: VaultHealthFeature::default(),
            // Derived Default: an empty allow-list, which is the fail-closed
            // state this feature must land in.
            user_sync: UserSyncFeature::default(),
            // Derived Default: an empty allow-list, which is the fail-closed
            // state this feature must land in.
            on_call_test: OnCallTestFeature::default(),
            access_email: AccessEmailConfig::default(),
            // Derived Default: `enabled` false and an empty allow-list, which
            // is the fail-closed state this feature must land in.
            fed_auth: FedAuthFeature::default(),
            // Derived Default: `enabled` false, an empty allow-list, and
            // every `*_contains` rule blank — which matches nothing. Three
            // independent reasons this lands disarmed.
            reaper: ReaperFeature::default(),
            // Derived Default, and the same three reasons.
            pingdom: PingdomFeature::default(),
            // Derived Default, and the same three reasons: off, nobody
            // allowed, every rule blank.
            unhealthy_host: UnhealthyHostFeature::default(),
            // Derived Default, and the same three reasons: off, nobody
            // allowed, no application named.
            instance_age: InstanceAgeFeature::default(),
            grafana: GrafanaFeature::default(),
            node_exporter_fix: NodeExporterFixFeature::default(),
            disk_grow: DiskGrowFeature::default(),
            // Derived Default: `enabled` false and an empty allow-list. Both
            // are required by the gate, so a features.json nobody can parse
            // hands out no power to stop a production instance.
            instance_power: InstancePowerFeature::default(),
            // Derived Default: off, nobody named. Both keys are required.
            duplicate_uuid: DuplicateUuidFeature::default(),
            tag_update: TagUpdateFeature::default(),
            // Derived Default: off, nobody allowed. Both are required by the
            // gate, so a features.json nobody can parse hands out no watcher
            // that acknowledges pages.
            custom_alerts: CustomAlertsFeature::default(),
            // Hand-written Default: `enabled` false and an empty allow-list,
            // both required by the gate, so an unparseable features.json
            // cannot arm a cluster-wide restart.
            cassandra_cert: CassandraCertFeature::default(),
            // Hand-written Default: `enabled` false and an empty allow-list,
            // both required by the gate, so an unparseable features.json
            // cannot arm a reinstall of the security agents.
            agent_remediation: AgentRemediationFeature::default(),
            // Derived Default: an empty priority list, which prioritises
            // nothing. This one is not a gate, so there is no fail-closed
            // state to reach — an unreadable features.json simply fetches in
            // the order the table is scrolled.
            resources: ResourcesFeature::default(),
        }
    }
}

impl Features {
    /// Auth for the alerts API, resolved environment → Windows Credential
    /// Manager (see `jsm_auth::load_auth`) — never from this struct, since
    /// none of the five JSM/Opsgenie credential values may live in the
    /// committed `assets/features.json`. Check `is_complete()` before using.
    ///
    /// **Do not call this per frame.** It is a `CredReadW` per field. Resolve
    /// it once (e.g. at startup) and cache the result — see how the GUI
    /// stores the answer once into `App::alerts_auth` and reuses it for both
    /// `alerts_visible_for` and every later alerts-API call.
    pub fn alerts_auth(&self) -> crate::alerts::AlertsAuth {
        crate::jsm_auth::load_auth()
    }

    /// True when the Alerts button should be shown to `user` — a complete
    /// set of credentials resolved *and* the user is on the allow-list.
    /// Fails closed.
    ///
    /// `auth` is a parameter, not a lookup, for the same reason
    /// this is resolved by the caller: resolving it reads
    /// the Windows registry, so the caller resolves it once (see
    /// `Self::alerts_auth`) and passes the answer in rather than this being
    /// re-resolved on every call.
    pub fn alerts_visible_for(&self, user: &str, auth: &crate::alerts::AlertsAuth) -> bool {
        auth.is_complete() && self.alerts.is_allowed_user(user)
    }

    /// True when `user` may see the **Jira Tickets** button.
    ///
    /// Two halves, like [`Self::alerts_visible_for`]: on the allow-list, and
    /// credentials that actually resolve. It takes the resolved auth as a
    /// parameter for the same reason that one does — resolving it is a
    /// `CredReadW` per field, so the GUI resolves it once at startup and
    /// hands the same value to every gate rather than each re-reading the
    /// credential store. A control that is visible but cannot work is worse
    /// than one that is absent, so this fails closed.
    pub fn jira_visible_for(&self, user: &str, auth: &crate::alerts::AlertsAuth) -> bool {
        auth.is_complete() && self.jira.is_allowed_user(user)
    }

    /// True when `user` gets the git integration — the PAT prompt on launch,
    /// the credential store populated by Prep Terminal, and the hardcoded
    /// default scripts. Fails closed — the shipped allow-list is empty.
    /// (The plain "Add Script" feature is available to everyone regardless.)
    pub fn git_scripts_enabled_for(&self, user: &str) -> bool {
        self.personal_scripts.is_allowed_user(user)
    }

    /// The hardcoded default scripts for `user` — empty unless they are on
    /// the allow-list.
    pub fn default_scripts_for(&self, user: &str) -> Vec<DefaultScript> {
        if self.git_scripts_enabled_for(user) {
            self.personal_scripts.default_scripts.clone()
        } else {
            Vec::new()
        }
    }

    /// True when the **Vault IAM Access** entry should be shown to `user`.
    /// Fails closed: a malformed features.json yields an empty allow-list.
    pub fn vault_iam_enabled_for(&self, user: &str) -> bool {
        self.vault_iam.is_allowed_user(user)
    }

    /// True when the **Vault Health Check** entry should be shown to `user`.
    /// Fails closed: a malformed features.json yields an empty allow-list.
    pub fn vault_health_enabled_for(&self, user: &str) -> bool {
        self.vault_health.is_allowed_user(user)
    }

    /// True when the destructive **Vault IAM Delete** entry should be shown to
    /// `user`. Requires both lists: you cannot be handed the delete without the
    /// create it undoes. Fails closed; the shipped delete list is empty.
    pub fn vault_iam_delete_enabled_for(&self, user: &str) -> bool {
        self.vault_iam.is_allowed_user(user)
            && self.vault_iam.is_delete_allowed_user(user)
    }

    /// True when the **Bastion User Sync** entry should be shown to `user`.
    /// Fails closed: a malformed features.json yields an empty allow-list,
    /// and the shipped file ships one.
    pub fn user_sync_enabled_for(&self, user: &str) -> bool {
        self.user_sync.is_allowed_user(user)
    }

    /// True when the automatic `fed up` login should run for `user`. Fails
    /// closed twice over: a malformed features.json leaves `enabled` false
    /// *and* the allow-list empty.
    pub fn fed_auth_enabled_for(&self, user: &str) -> bool {
        self.fed_auth.is_allowed_user(user)
    }

    /// Host the git credential store is scoped to.
    pub fn git_host(&self) -> String {
        self.personal_scripts.host()
    }

    /// True when `user` may run unattended reaper remediation. Fails closed:
    /// the feature must be switched on *and* the user named explicitly.
    pub fn reaper_enabled_for(&self, user: &str) -> bool {
        self.reaper.enabled && self.reaper.is_allowed_user(user)
    }

    /// True when the pingdom watcher may run for `user`.
    ///
    /// Deliberately independent of [`Self::reaper_enabled_for`]: the two
    /// watchers share a feed and nothing else, and one being disarmed must
    /// never disarm the other.
    pub fn pingdom_enabled_for(&self, user: &str) -> bool {
        self.pingdom.is_allowed_user(user)
    }

    /// True when the unhealthy-host watcher may run for `user`. Independent
    /// of the other two watchers' gates for the same reason they are of each
    /// other.
    pub fn unhealthy_host_enabled_for(&self, user: &str) -> bool {
        self.unhealthy_host.is_allowed_user(user)
    }

    /// True when the instance-age watcher may run for `user`. Independent of
    /// the other three watchers' gates for the same reason they are of each
    /// other.
    pub fn instance_age_enabled_for(&self, user: &str) -> bool {
        self.instance_age.is_allowed_user(user)
    }

    /// True when the Grafana watcher may run for `user`. Independent of the
    /// other watchers' gates.
    pub fn grafana_enabled_for(&self, user: &str) -> bool {
        self.grafana.is_allowed_user(user)
    }

    /// True when the node-exporter watcher may run for `user`.
    pub fn node_exporter_fix_enabled_for(&self, user: &str) -> bool {
        self.node_exporter_fix.is_allowed_user(user)
    }

    /// True when `user` (the OS user) is on
    /// `node_exporter_fix.windows_credential_users`: only then may a playbook
    /// batch read the vault password from Windows Credential Manager after a
    /// blank Fix Missing Agent Info box. `"*"` is not honoured; an empty user
    /// is on no list.
    pub fn node_exporter_windows_credential_for(&self, user: &str) -> bool {
        names_user(&self.node_exporter_fix.windows_credential_users, user)
    }

    /// True when the disk-utilization watcher may run for `user`.
    pub fn disk_grow_enabled_for(&self, user: &str) -> bool {
        self.disk_grow.is_allowed_user(user)
    }

    /// True when the Inventory tab's **Start / Stop / Restart** entries
    /// should be shown to `user`.
    ///
    /// Fails closed twice over: a malformed features.json leaves `enabled`
    /// false *and* the allow-list empty, and the shipped file ships both.
    /// The menu is hidden rather than disabled when this is false — a
    /// greyed-out "Stop instance" invites a support question that the answer
    /// to is "you are not allowed", which the startup `gates:` line already
    /// says.
    pub fn instance_power_enabled_for(&self, user: &str) -> bool {
        self.instance_power.enabled && self.instance_power.is_allowed_user(user)
    }

    /// Whether Scripts -> Fix Duplicate UUID is offered to `user`: enabled
    /// AND named (`"*"` does not count).
    pub fn duplicate_uuid_enabled_for(&self, user: &str) -> bool {
        self.duplicate_uuid.enabled && self.duplicate_uuid.is_listed_user(user)
    }

    /// Whether Scripts -> Update Tag is offered to `user`: enabled AND named
    /// (`"*"` does not count).
    pub fn tag_update_enabled_for(&self, user: &str) -> bool {
        self.tag_update.enabled && user_in_list(&self.tag_update.allowed_users, user)
    }

    /// Whether `user` is named on `duplicate_uuid.allowed_users`, enabled or
    /// not: who reads the feature's log lines.
    pub fn duplicate_uuid_is_listed_user(&self, user: &str) -> bool {
        self.duplicate_uuid.is_listed_user(user)
    }

    /// Whether the custom-alerts dialog and poll are offered to `user`: the
    /// flag AND the name, hidden rather than greyed out.
    pub fn custom_alerts_enabled_for(&self, user: &str) -> bool {
        self.custom_alerts.is_allowed_user(user)
    }

    /// Whether the Cassandra Cert dialog is offered to `user`: the flag AND
    /// the name, hidden rather than greyed out, like the power entries.
    pub fn cassandra_cert_enabled_for(&self, user: &str) -> bool {
        self.cassandra_cert.enabled && self.cassandra_cert.is_allowed_user(user)
    }

    /// Whether Scripts -> On-Call -> Agent Remediation is offered to `user`:
    /// the flag AND the name, `"*"` not honoured, hidden rather than greyed.
    pub fn agent_remediation_enabled_for(&self, user: &str) -> bool {
        self.agent_remediation.is_allowed_user(user)
    }

    /// True when `name` is on the protected never-delete list (case- and
    /// whitespace-insensitive).
    pub fn is_protected_user(&self, name: &str) -> bool {
        let n = name.trim().to_ascii_lowercase();
        self.protected_users
            .iter()
            .any(|p| p.trim().to_ascii_lowercase() == n)
    }
}

/// Parse the bundled feature flags, falling back to all-off if the JSON is
/// malformed (fail closed — never enable a gated action by accident).
pub fn load() -> Features {
    serde_json::from_str(&bundled_features()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_features_parse() {
        // The shipped file must always parse; a typo there would silently
        // disable every gate.
        // Also exercises the build-time obfuscation round-trip.
        let parsed: std::result::Result<Features, _> =
            serde_json::from_str(&bundled_features());
        assert!(parsed.is_ok(), "assets/features.json failed to parse");
    }

    #[test]
    fn access_email_domains_default_to_empty() {
        assert!(AccessEmailConfig::default().email_domains.is_empty());
    }

    #[test]
    fn access_email_domains_accept_a_list() {
        // Staff can receive mail on more than one domain, so any of them is a
        // valid destination.
        let cfg: AccessEmailConfig =
            serde_json::from_str(r#"{"email_domains":["a.com","b.com"]}"#).expect("parses");
        assert_eq!(cfg.email_domains, vec!["a.com", "b.com"]);
        // Unlisted fields still fall back to the Default impl.
        assert!(cfg.enabled);
    }

    #[test]
    fn a_single_domain_string_is_still_accepted() {
        // The field started life as a plain string; existing files must keep
        // working, and one domain is the common case.
        let cfg: AccessEmailConfig =
            serde_json::from_str(r#"{"email_domain":"xyz.com"}"#).expect("parses");
        assert_eq!(cfg.email_domains, vec!["xyz.com"]);
    }

    #[test]
    fn a_comma_separated_domain_string_is_split() {
        let cfg: AccessEmailConfig =
            serde_json::from_str(r#"{"email_domains":"a.com, b.com"}"#).expect("parses");
        assert_eq!(cfg.email_domains, vec!["a.com", "b.com"]);
    }

    #[test]
    fn blank_and_empty_domain_entries_are_dropped() {
        // A blank value means "no check"; it must not become a domain named ""
        // that nothing can ever match.
        let cfg: AccessEmailConfig =
            serde_json::from_str(r#"{"email_domains":["a.com","","  "]}"#).expect("parses");
        assert_eq!(cfg.email_domains, vec!["a.com"]);
        let blank: AccessEmailConfig =
            serde_json::from_str(r#"{"email_domains":""}"#).expect("parses");
        assert!(blank.email_domains.is_empty());
    }

    #[test]
    fn access_email_local_suffixes_default_to_empty() {
        // Empty is the shape the check has always had: bare stem plus an
        // optional number, nothing else.
        assert!(AccessEmailConfig::default().email_local_suffixes.is_empty());
    }

    #[test]
    fn access_email_local_suffixes_accept_a_list() {
        let cfg: AccessEmailConfig =
            serde_json::from_str(r#"{"email_local_suffixes":[".cw",".ctr"]}"#).expect("parses");
        assert_eq!(cfg.email_local_suffixes, vec![".cw", ".ctr"]);
    }

    #[test]
    fn a_comma_separated_suffix_string_is_split() {
        let cfg: AccessEmailConfig =
            serde_json::from_str(r#"{"email_local_suffixes":".cw, .ctr"}"#).expect("parses");
        assert_eq!(cfg.email_local_suffixes, vec![".cw", ".ctr"]);
    }

    #[test]
    fn suffixes_are_lower_cased_and_blanks_dropped() {
        // The address they are matched against is compared in lower case, so a
        // ".CW" written in features.json must not become a suffix nothing can
        // match. A blank entry would match everything, which is worse.
        let cfg: AccessEmailConfig =
            serde_json::from_str(r#"{"email_local_suffixes":[".CW","","  "]}"#).expect("parses");
        assert_eq!(cfg.email_local_suffixes, vec![".cw"]);
    }

    #[test]
    fn access_email_auto_run_defaults_on_and_can_be_disabled() {
        assert!(AccessEmailConfig::default().auto_run);
        let cfg: AccessEmailConfig =
            serde_json::from_str(r#"{"auto_run":false}"#).expect("parses");
        assert!(!cfg.auto_run);
    }

    #[test]
    fn unknown_keys_are_ignored() {
        // Extra keys (like _comment) must not break parsing.
        let f: Features =
            serde_json::from_str(r#"{"_comment":"hi","allow_delete_user":true}"#)
                .expect("should parse");
        assert!(f.allow_delete_user);
    }

    #[test]
    fn missing_key_defaults_off() {
        let f: Features = serde_json::from_str("{}").expect("should parse");
        assert!(!f.allow_delete_user);
    }

    #[test]
    fn bastion_filters_default_to_bastion() {
        // Missing filter keys fall back to "bastion".
        let f: Features =
            serde_json::from_str(r#"{"allow_delete_user":true}"#).expect("should parse");
        assert_eq!(f.primary_bastion_filter, "bastion");
        assert_eq!(f.secondary_bastion_filter, "bastion");
    }

    #[test]
    fn bastion_filters_can_be_overridden() {
        let f: Features = serde_json::from_str(
            r#"{"primary_bastion_filter":"prod-a","secondary_bastion_filter":"prod-b"}"#,
        )
        .expect("should parse");
        assert_eq!(f.primary_bastion_filter, "prod-a");
        assert_eq!(f.secondary_bastion_filter, "prod-b");
    }

    #[test]
    fn protected_users_default_and_case_insensitive() {
        let f = Features::default();
        assert!(f.is_protected_user("ec2-user"));
        assert!(f.is_protected_user("SSM-User"));
        assert!(f.is_protected_user(" root "));
        assert!(!f.is_protected_user("test.user"));
    }

    #[test]
    fn protected_users_missing_key_uses_defaults() {
        let f: Features = serde_json::from_str("{}").expect("should parse");
        assert!(f.is_protected_user("ssm-user"));
    }

    fn alerts_features(allowed: &str) -> Features {
        serde_json::from_str(&format!(r#"{{"alerts":{{"allowed_users":{allowed}}}}}"#))
            .expect("should parse")
    }

    /// A fully resolved auth, as if Windows Credential Manager (or the
    /// environment) had every field set. Built by hand rather than through
    /// `jsm_auth::load_auth`, which touches the real registry/environment
    /// and would make these tests flaky on a machine that happens to have
    /// `JIRA_TOKEN` etc. exported for real use.
    fn complete_alerts_auth() -> crate::alerts::AlertsAuth {
        crate::alerts::AlertsAuth {
            email: "a@b.c".to_string(),
            token: "tok".to_string(),
            cloud_id: "cid".to_string(),
        }
    }

    #[test]
    fn alerts_hidden_when_user_not_on_allow_list() {
        let f = alerts_features(r#"["bconrad"]"#);
        let auth = complete_alerts_auth();
        assert!(f.alerts_visible_for("bconrad", &auth));
        assert!(f.alerts_visible_for("BConrad", &auth)); // case-insensitive
        assert!(!f.alerts_visible_for("someone.else", &auth));
        assert!(!f.alerts_visible_for("", &auth)); // unknown user → hidden
    }

    fn jira_features(allowed: &str) -> Features {
        serde_json::from_str(&format!(r#"{{"jira":{{"allowed_users":{allowed}}}}}"#))
            .expect("should parse")
    }

    #[test]
    fn jira_button_needs_both_the_allow_list_and_working_credentials() {
        let f = jira_features(r#"["bconrad"]"#);
        let auth = complete_alerts_auth();
        assert!(f.jira_visible_for("bconrad", &auth));
        assert!(f.jira_visible_for("BConrad", &auth), "usernames are case-insensitive");
        assert!(!f.jira_visible_for("someone.else", &auth));
        assert!(!f.jira_visible_for("", &auth), "unknown user -> hidden");
        // A visible control that cannot work is worse than an absent one, so
        // no credentials means no button however the allow-list reads.
        assert!(!f.jira_visible_for("bconrad", &crate::alerts::AlertsAuth::default()));
    }

    #[test]
    fn jira_wildcard_shows_to_everyone_and_an_empty_list_to_nobody() {
        assert!(jira_features(r#"["*"]"#).jira_visible_for("anyone", &complete_alerts_auth()));
        assert!(!jira_features("[]").jira_visible_for("bconrad", &complete_alerts_auth()));
    }

    #[test]
    fn the_shipped_features_json_hides_jira_until_someone_is_opted_in() {
        // Same stance as `alerts`: the button is an opt-in, not a default.
        // If this ever needs to ship open, change the file -- not this
        // assertion.
        let f = load();
        assert!(f.jira.allowed_users.is_empty());
        assert!(!f.jira.is_allowed_user("anyone"));
        assert!(!f.jira_visible_for("bconrad", &complete_alerts_auth()));
    }

    #[test]
    fn a_malformed_features_file_hides_the_jira_button_from_everyone() {
        // `Default` is what an unparseable file falls back to. It matches the
        // shipped file today; the point of asserting it separately is that it
        // must stay closed even if the shipped file is later opened up.
        let f = Features::default();
        assert!(f.jira.allowed_users.is_empty());
        assert!(!f.jira_visible_for("bconrad", &complete_alerts_auth()));
    }

    #[test]
    fn alerts_wildcard_shows_to_everyone() {
        let f = alerts_features(r#"["*"]"#);
        assert!(f.alerts_visible_for("anyone", &complete_alerts_auth()));
    }

    #[test]
    fn alerts_empty_allow_list_hides_from_everyone() {
        let f = alerts_features("[]");
        assert!(!f.alerts_visible_for("bconrad", &complete_alerts_auth()));
    }

    #[test]
    fn alerts_hidden_when_credentials_do_not_resolve() {
        // On the allow-list, but nothing resolved from Credential Manager or
        // the environment → nothing to query, so no button. This is the
        // replacement for the old "no cloud_id/email compiled in" case: those
        // fields no longer exist in features.json at all.
        let f: Features =
            serde_json::from_str(r#"{"alerts":{"allowed_users":["*"]}}"#).expect("should parse");
        assert!(!f.alerts_visible_for("bconrad", &crate::alerts::AlertsAuth::default()));
    }

    fn vault_iam_features(allowed: &str) -> Features {
        serde_json::from_str(&format!(
            r#"{{"vault_iam":{{"allowed_users":{allowed}}}}}"#
        ))
        .expect("should parse")
    }

    fn vault_health_features(allowed: &str) -> Features {
        serde_json::from_str(&format!(
            r#"{{"vault_health":{{"allowed_users":{allowed}}}}}"#
        ))
        .expect("should parse")
    }

    #[test]
    fn vault_health_wildcard_shows_to_everyone() {
        assert!(vault_health_features(r#"["*"]"#).vault_health_enabled_for("anyone"));
    }

    #[test]
    fn vault_health_follows_a_named_allow_list() {
        let f = vault_health_features(r#"["bconrad"]"#);
        assert!(f.vault_health_enabled_for("bconrad"));
        assert!(f.vault_health_enabled_for(" BConrad "));
        assert!(!f.vault_health_enabled_for("someone.else"));
    }

    #[test]
    fn vault_health_defaults_to_nobody() {
        let absent: Features = serde_json::from_str("{}").expect("should parse");
        assert!(!absent.vault_health_enabled_for("bconrad"));
        assert!(!Features::default().vault_health_enabled_for("bconrad"));
        assert!(!vault_health_features("[]").vault_health_enabled_for("bconrad"));
        // An unknown user (empty name) is on no list, wildcard included.
        assert!(!vault_health_features(r#"["*"]"#).vault_health_enabled_for(""));
    }

    #[test]
    fn the_shipped_features_file_declares_vault_health() {
        let f: Features =
            serde_json::from_str(include_str!("../assets/features.json")).expect("parses");
        assert!(f.vault_health_enabled_for("anyone"));
    }

    #[test]
    fn vault_iam_wildcard_shows_to_everyone() {
        // The shipped features.json setting.
        let f = vault_iam_features(r#"["*"]"#);
        assert!(f.vault_iam_enabled_for("anyone"));
    }

    #[test]
    fn vault_iam_follows_a_named_allow_list() {
        let f = vault_iam_features(r#"["bconrad"]"#);
        assert!(f.vault_iam_enabled_for("bconrad"));
        assert!(f.vault_iam_enabled_for(" BConrad ")); // trimmed, case-insensitive
        assert!(!f.vault_iam_enabled_for("someone.else"));
    }

    #[test]
    fn vault_iam_empty_allow_list_hides_from_everyone() {
        assert!(!vault_iam_features("[]").vault_iam_enabled_for("bconrad"));
    }

    #[test]
    fn vault_iam_fails_closed_when_absent_or_user_unknown() {
        // A features.json with no vault_iam section at all, and the case where
        // neither USER nor USERNAME is set.
        let f: Features = serde_json::from_str("{}").expect("should parse");
        assert!(!f.vault_iam_enabled_for("bconrad"));
        assert!(!vault_iam_features(r#"["*"]"#).vault_iam_enabled_for(""));
        // A malformed file falls back to Default, which must also be closed.
        assert!(!Features::default().vault_iam_enabled_for("bconrad"));
    }

    #[test]
    fn shipped_features_show_vault_iam_to_everyone() {
        // Guards the shipped assets/features.json against an accidental edit
        // that would hide the entry from all users.
        let f = load();
        assert!(
            f.vault_iam_enabled_for("any.user"),
            "assets/features.json should ship vault_iam.allowed_users = [\"*\"]"
        );
    }

    /// User Sync reads and writes accounts on both bastions and can install a
    /// root cron entry, so it ships closed like alerts and personal_scripts —
    /// an admin adds names and rebuilds.
    #[test]
    fn user_sync_is_hidden_by_default() {
        let f = load();
        assert!(
            !f.user_sync_enabled_for("any.user"),
            "assets/features.json must ship an empty user_sync.allowed_users"
        );
        assert!(f.user_sync.allowed_users.is_empty());
    }

    #[test]
    fn user_sync_allow_list_is_honoured() {
        let f: Features =
            serde_json::from_str(r#"{"user_sync":{"allowed_users":["bconrad"]}}"#).expect("parses");
        assert!(f.user_sync_enabled_for("bconrad"));
        assert!(f.user_sync_enabled_for("BConrad"), "match is case-insensitive");
        assert!(!f.user_sync_enabled_for("someone.else"));

        let all: Features =
            serde_json::from_str(r#"{"user_sync":{"allowed_users":["*"]}}"#).expect("parses");
        assert!(all.user_sync_enabled_for("anyone"));
    }

    /// A malformed file must not hand out a feature that writes accounts.
    #[test]
    fn user_sync_fails_closed_on_a_missing_section() {
        let f: Features = serde_json::from_str("{}").expect("parses");
        assert!(!f.user_sync_enabled_for("anyone"));
        assert!(!Features::default().user_sync_enabled_for("anyone"));
    }

    // ---- instance_power ---------------------------------------------

    #[test]
    fn the_shipped_file_hands_instance_power_to_nobody() {
        let f = load();
        assert!(
            !f.instance_power_enabled_for("any.user"),
            "assets/features.json must ship instance_power switched off with \
             an empty allowed_users"
        );
    }

    // ---- tag_update -------------------------------------------------

    #[test]
    fn tag_update_needs_the_flag_and_a_name_or_the_wildcard() {
        let on: Features = serde_json::from_str(
            r#"{"tag_update":{"enabled":true,"allowed_users":["bconrad"]}}"#,
        )
        .unwrap();
        assert!(on.tag_update_enabled_for("BConrad"));
        assert!(!on.tag_update_enabled_for("other"));
        assert!(!on.tag_update_enabled_for(""));
        let star: Features =
            serde_json::from_str(r#"{"tag_update":{"enabled":true,"allowed_users":["*"]}}"#).unwrap();
        assert!(star.tag_update_enabled_for("anyone"));
        assert!(!star.tag_update_enabled_for(""), "an unknown user is still refused");
        let off: Features = serde_json::from_str(
            r#"{"tag_update":{"enabled":false,"allowed_users":["bconrad"]}}"#,
        )
        .unwrap();
        assert!(!off.tag_update_enabled_for("bconrad"));
        assert!(!Features::default().tag_update_enabled_for("bconrad"));
    }

    // ---- duplicate_uuid ---------------------------------------------

    #[test]
    fn the_shipped_file_hands_duplicate_uuid_to_everyone() {
        // Opened for all users at the maintainer's request (2026-12-04).
        let f = load();
        assert!(f.duplicate_uuid.enabled, "ships switched on");
        assert!(f.duplicate_uuid_enabled_for("any.user"));
        assert!(!f.duplicate_uuid_enabled_for(""), "an unknown user is still refused");
    }

    #[test]
    fn duplicate_uuid_needs_the_flag_and_the_name() {
        let on: Features = serde_json::from_str(
            r#"{"duplicate_uuid":{"enabled":true,"allowed_users":["bconrad"]}}"#,
        )
        .unwrap();
        assert!(on.duplicate_uuid_enabled_for("bconrad"));
        assert!(on.duplicate_uuid_enabled_for("BConrad"), "case-insensitive");
        assert!(!on.duplicate_uuid_enabled_for("someone.else"));
        let off: Features = serde_json::from_str(
            r#"{"duplicate_uuid":{"enabled":false,"allowed_users":["bconrad"]}}"#,
        )
        .unwrap();
        assert!(!off.duplicate_uuid_enabled_for("bconrad"));
        let empty: Features =
            serde_json::from_str(r#"{"duplicate_uuid":{"enabled":true,"allowed_users":[]}}"#)
                .unwrap();
        assert!(!empty.duplicate_uuid_enabled_for("bconrad"));
        let star: Features =
            serde_json::from_str(r#"{"duplicate_uuid":{"enabled":true,"allowed_users":["*"]}}"#)
                .unwrap();
        assert!(star.duplicate_uuid_enabled_for("bconrad"), "wildcard honoured");
        assert!(star.duplicate_uuid_is_listed_user("bconrad"));
        assert!(!star.duplicate_uuid_enabled_for(""), "an unknown user is still refused");
        let star_off: Features =
            serde_json::from_str(r#"{"duplicate_uuid":{"enabled":false,"allowed_users":["*"]}}"#)
                .unwrap();
        assert!(!star_off.duplicate_uuid_enabled_for("bconrad"), "enabled is still required");
    }

    #[test]
    fn duplicate_uuid_log_visibility_follows_the_name_not_the_flag() {
        let f: Features = serde_json::from_str(
            r#"{"duplicate_uuid":{"enabled":false,"allowed_users":["bconrad"]}}"#,
        )
        .unwrap();
        assert!(f.duplicate_uuid_is_listed_user("bconrad"));
        assert!(!f.duplicate_uuid_enabled_for("bconrad"));
    }

    #[test]
    fn an_unparseable_features_file_hides_duplicate_uuid() {
        assert!(!Features::default().duplicate_uuid_enabled_for("bconrad"));
    }

    // ---- custom_alerts ----------------------------------------------

    #[test]
    fn the_shipped_file_hands_custom_alerts_to_nobody() {
        let f = load();
        assert!(
            !f.custom_alerts_enabled_for("any.user"),
            "assets/features.json must ship custom_alerts switched off with \
             an empty allowed_users"
        );
        assert!(!f.custom_alerts.enabled);
        assert!(f.custom_alerts.allowed_users.is_empty());
    }

    #[test]
    fn custom_alerts_needs_the_flag_and_the_name() {
        let armed: Features = serde_json::from_str(
            r#"{"custom_alerts":{"enabled":true,"allowed_users":["john"]}}"#,
        )
        .unwrap();
        assert!(armed.custom_alerts_enabled_for("john"));
        assert!(armed.custom_alerts_enabled_for("John"), "case-insensitive");
        assert!(armed.custom_alerts_enabled_for(" john "), "trimmed");
        assert!(!armed.custom_alerts_enabled_for("rick"), "another user gets nothing");

        let named_but_off: Features = serde_json::from_str(
            r#"{"custom_alerts":{"enabled":false,"allowed_users":["john"]}}"#,
        )
        .unwrap();
        assert!(!named_but_off.custom_alerts_enabled_for("john"));

        let on_but_unnamed: Features =
            serde_json::from_str(r#"{"custom_alerts":{"enabled":true,"allowed_users":[]}}"#)
                .unwrap();
        assert!(!on_but_unnamed.custom_alerts_enabled_for("john"));
    }

    #[test]
    fn custom_alerts_does_not_honour_a_wildcard() {
        // This acknowledges live pages and can ring a phone, so a stray "*"
        // must not arm it for everyone.
        let everyone: Features = serde_json::from_str(
            r#"{"custom_alerts":{"enabled":true,"allowed_users":["*"]}}"#,
        )
        .unwrap();
        assert!(!everyone.custom_alerts_enabled_for("anyone"));
        assert!(!everyone.custom_alerts.is_listed_user("anyone"));
    }

    #[test]
    fn custom_alerts_fails_closed() {
        let armed: Features = serde_json::from_str(
            r#"{"custom_alerts":{"enabled":true,"allowed_users":["john"]}}"#,
        )
        .unwrap();
        assert!(!armed.custom_alerts_enabled_for(""), "an unknown user is on no list");
        assert!(!armed.custom_alerts_enabled_for("   "));

        let missing: Features = serde_json::from_str("{}").unwrap();
        assert!(!missing.custom_alerts_enabled_for("john"));
        assert!(!Features::default().custom_alerts_enabled_for("john"));
    }

    #[test]
    fn a_listed_user_is_listed_even_when_the_feature_is_off() {
        // Decides who reads the feature's log lines: the person it is for
        // must still see the "switched off" line.
        let f: Features = serde_json::from_str(
            r#"{"custom_alerts":{"enabled":false,"allowed_users":["john"]}}"#,
        )
        .unwrap();
        assert!(f.custom_alerts.is_listed_user("john"));
        assert!(!f.custom_alerts.is_listed_user("rick"));
    }

    #[test]
    fn cassandra_cert_ships_closed() {
        let f = Features::default();
        assert!(!f.cassandra_cert.enabled);
        assert!(f.cassandra_cert.allowed_users.is_empty());
        assert!(!f.cassandra_cert_enabled_for("any.user"));
    }

    #[test]
    fn agent_remediation_defaults_closed() {
        let f = Features::default();
        assert!(!f.agent_remediation.enabled);
        assert!(f.agent_remediation.allowed_users.is_empty());
        assert!(!f.agent_remediation_enabled_for("any.user"));
        let missing: Features = serde_json::from_str("{}").unwrap();
        assert!(!missing.agent_remediation_enabled_for("any.user"));
    }

    #[test]
    fn agent_remediation_needs_the_flag_and_the_name() {
        let named_only: Features = serde_json::from_str(
            r#"{"agent_remediation":{"enabled":false,"allowed_users":["john"]}}"#,
        )
        .unwrap();
        assert!(!named_only.agent_remediation_enabled_for("john"), "name alone is not enough");
        let on_only: Features = serde_json::from_str(
            r#"{"agent_remediation":{"enabled":true,"allowed_users":[]}}"#,
        )
        .unwrap();
        assert!(!on_only.agent_remediation_enabled_for("john"), "the flag alone is not enough");
        let both: Features = serde_json::from_str(
            r#"{"agent_remediation":{"enabled":true,"allowed_users":["John"]}}"#,
        )
        .unwrap();
        assert!(both.agent_remediation_enabled_for("john"), "case-insensitive");
        assert!(!both.agent_remediation_enabled_for("rick"));
        assert!(!both.agent_remediation_enabled_for(""), "an unknown user is on no list");
    }

    #[test]
    fn agent_remediation_does_not_honour_a_wildcard() {
        // It reinstalls security agents on live hosts: a stray "*" must not
        // hand that to everyone, nor open its log lines.
        let everyone: Features = serde_json::from_str(
            r#"{"agent_remediation":{"enabled":true,"allowed_users":["*"]}}"#,
        )
        .unwrap();
        assert!(!everyone.agent_remediation_enabled_for("anyone"));
        assert!(!everyone.agent_remediation.is_listed_user("anyone"));
    }

    #[test]
    fn agent_remediation_lists_a_named_user_even_when_off() {
        // Decides who reads its log lines: the person it is for must still
        // see the "switched off" line.
        let f: Features = serde_json::from_str(
            r#"{"agent_remediation":{"enabled":false,"allowed_users":["john"]}}"#,
        )
        .unwrap();
        assert!(f.agent_remediation.is_listed_user("john"));
        assert!(!f.agent_remediation.is_listed_user("rick"));
    }

    #[test]
    fn agent_remediation_tunables_resolve_to_safe_values() {
        let d = AgentRemediationFeature::default();
        assert_eq!(d.resolved_host_log_dir(), "/home/ec2-user/logs");
        assert_eq!(d.resolved_ssm_timeout_secs(), 900);
        assert_eq!(d.resolved_poll_secs(), 10);
        let f = AgentRemediationFeature {
            host_log_dir: "/opt/logs/".into(),
            ssm_timeout_secs: 5,
            poll_secs: 1,
            ..Default::default()
        };
        assert_eq!(f.resolved_host_log_dir(), "/opt/logs");
        assert_eq!(f.resolved_ssm_timeout_secs(), 30, "floored");
        assert_eq!(f.resolved_poll_secs(), 2, "floored");
        let relative = AgentRemediationFeature { host_log_dir: "logs".into(), ..Default::default() };
        assert_eq!(relative.resolved_host_log_dir(), "/home/ec2-user/logs");
    }

    #[test]
    fn cassandra_cert_needs_the_flag_and_the_name() {
        let mut f = Features::default();
        f.cassandra_cert.allowed_users = vec!["bconrad".into()];
        assert!(!f.cassandra_cert_enabled_for("bconrad"), "name alone is not enough");
        f.cassandra_cert.enabled = true;
        assert!(f.cassandra_cert_enabled_for("BConrad"), "case-insensitive");
        assert!(!f.cassandra_cert_enabled_for("someone.else"));
    }

    #[test]
    fn cassandra_cert_watch_defaults_and_clamps() {
        let d = CassandraCertFeature::default();
        assert_eq!(d.watch_secs(), (60, 300));
        let odd = CassandraCertFeature {
            restart_stable_secs: 0,
            restart_ceiling_secs: 10,
            ..CassandraCertFeature::default()
        };
        // Required is at least 1s; the ceiling always leaves room to succeed.
        assert_eq!(odd.watch_secs(), (1, 31));
        let tight = CassandraCertFeature {
            restart_stable_secs: 120,
            restart_ceiling_secs: 60,
            ..CassandraCertFeature::default()
        };
        assert_eq!(tight.watch_secs(), (120, 150));
    }

    #[test]
    fn the_bundled_features_declare_cassandra_cert_closed() {
        let f: Features = serde_json::from_str(&bundled_features()).expect("parses");
        assert!(!f.cassandra_cert.enabled);
        assert!(f.cassandra_cert.allowed_users.is_empty());
    }

    /// Both halves are required, so a stray `["*"]` copied into the file
    /// cannot start and stop production instances for a whole site on its
    /// own — the same two-key stance `reaper` and `fed_auth` take.
    #[test]
    fn instance_power_needs_the_flag_and_the_name() {
        let armed: Features = serde_json::from_str(
            r#"{"instance_power":{"enabled":true,"allowed_users":["bconrad"]}}"#,
        )
        .expect("parses");
        assert!(armed.instance_power_enabled_for("bconrad"));
        assert!(armed.instance_power_enabled_for("BConrad"), "case-insensitive");
        assert!(!armed.instance_power_enabled_for("someone.else"));

        let named_but_off: Features = serde_json::from_str(
            r#"{"instance_power":{"enabled":false,"allowed_users":["bconrad"]}}"#,
        )
        .expect("parses");
        assert!(!named_but_off.instance_power_enabled_for("bconrad"));

        let on_but_unnamed: Features =
            serde_json::from_str(r#"{"instance_power":{"enabled":true,"allowed_users":[]}}"#)
                .expect("parses");
        assert!(!on_but_unnamed.instance_power_enabled_for("anyone"));

        let everyone: Features = serde_json::from_str(
            r#"{"instance_power":{"enabled":true,"allowed_users":["*"]}}"#,
        )
        .expect("parses");
        assert!(everyone.instance_power_enabled_for("anyone"));
    }

    /// A features.json nobody can parse must not hand out the power to stop
    /// a production box.
    #[test]
    fn instance_power_fails_closed_on_a_missing_section() {
        let f: Features = serde_json::from_str("{}").expect("parses");
        assert!(!f.instance_power_enabled_for("anyone"));
        assert!(!Features::default().instance_power_enabled_for("anyone"));
    }

    #[test]
    fn the_on_call_test_gate_follows_the_shared_allow_list_rules() {
        let nobody = OnCallTestFeature { allowed_users: vec![] };
        assert!(!nobody.is_allowed_user("brandon"));

        let everyone = OnCallTestFeature { allowed_users: vec!["*".to_string()] };
        assert!(everyone.is_allowed_user("anyone"));

        let named = OnCallTestFeature {
            allowed_users: vec!["Brandon".to_string()],
        };
        assert!(named.is_allowed_user("brandon"), "match is case-insensitive");
        assert!(!named.is_allowed_user("someone_else"));
    }

    #[test]
    fn the_on_call_test_gate_deserializes_from_the_key_it_ships_under() {
        // `#[serde(default)]` means a missing or renamed key yields an empty
        // allow-list -- indistinguishable from a correctly-shipped closed
        // gate, so renaming it would disable the feature permanently and
        // silently. Constructing `OnCallTestFeature` directly cannot catch
        // that; only parsing an *open* gate out of JSON pins the key name.
        let open: Features =
            serde_json::from_str(r#"{"on_call_test":{"allowed_users":["*"]}}"#).expect("parses");
        assert!(open.on_call_test.is_allowed_user("anyone"));

        // And the shipped file really carries the block, rather than relying
        // on the default to look the same as a closed gate.
        assert!(
            bundled_features().contains("\"on_call_test\""),
            "assets/features.json must carry an on_call_test block"
        );

        // A file without the key still fails closed, which is why the
        // assertion above cannot be replaced by "the list is empty".
        let missing: Features = serde_json::from_str("{}").expect("parses");
        assert!(!missing.on_call_test.is_allowed_user("anyone"));
    }

    #[test]
    fn the_shipped_on_call_test_gate_is_closed() {
        // It sends mail out of the org. It ships to nobody, and handing it
        // out is a deliberate edit plus a rebuild -- same posture as
        // user_sync and alerts.
        let shipped = load();
        assert!(
            shipped.on_call_test.allowed_users.is_empty(),
            "on_call_test must ship with an empty allow-list"
        );
    }

    #[test]
    fn vault_iam_delete_is_hidden_by_default() {
        // Everyone sees create in the shipped file; nobody sees delete.
        let f = load();
        assert!(f.vault_iam_enabled_for("any.user"));
        assert!(
            !f.vault_iam_delete_enabled_for("any.user"),
            "assets/features.json must ship an empty delete_allowed_users"
        );
    }

    #[test]
    fn shipped_features_keep_the_fed_refresh_off() {
        // The refresh runs a corporate CLI on a timer and pops a browser
        // window. That is opt-in per site: an admin has to set enabled AND
        // name the user.
        let f = load();
        assert!(
            !f.fed_auth_enabled_for("any.user"),
            "assets/features.json must ship fed_auth disabled with an empty allow-list"
        );
        assert!(!f.fed_auth.enabled, "fed_auth.enabled must ship false");
        assert!(
            f.fed_auth.allowed_users.is_empty(),
            "fed_auth.allowed_users must ship empty"
        );
    }

    #[test]
    fn the_fed_refresh_needs_both_the_switch_and_the_list() {
        // Either half alone is not enough — a stray ["*"] must not switch this
        // on for a whole site, and `enabled` must not switch it on for users
        // nobody named.
        let list_only: Features =
            serde_json::from_str(r#"{"fed_auth":{"allowed_users":["*"]}}"#).expect("parses");
        assert!(!list_only.fed_auth_enabled_for("bconrad"));

        let switch_only: Features =
            serde_json::from_str(r#"{"fed_auth":{"enabled":true}}"#).expect("parses");
        assert!(!switch_only.fed_auth_enabled_for("bconrad"));

        let both: Features =
            serde_json::from_str(r#"{"fed_auth":{"enabled":true,"allowed_users":["bconrad"]}}"#)
                .expect("parses");
        assert!(both.fed_auth_enabled_for("bconrad"));
        assert!(both.fed_auth_enabled_for("BConrad"), "case-insensitive");
        assert!(!both.fed_auth_enabled_for("someone.else"));
        assert!(!both.fed_auth_enabled_for(""), "unknown user fails closed");
    }

    #[test]
    fn the_fed_refresh_fails_closed_when_absent_or_malformed() {
        let absent: Features = serde_json::from_str("{}").expect("parses");
        assert!(!absent.fed_auth_enabled_for("bconrad"));
        assert!(!Features::default().fed_auth_enabled_for("bconrad"));
    }

    /// The shipped PowerShell must be pure ASCII.
    ///
    /// Windows PowerShell 5.1 reads a `.ps1` with no BOM as Windows-1252,
    /// not UTF-8. An em dash is UTF-8 `E2 80 94`, and that trailing `0x94`
    /// decodes as U+201D -- a smart closing quote, which PowerShell honours
    /// as a string delimiter. One inside a double-quoted string therefore
    /// ends the string early, turns the remainder of the line into code, and
    /// the file stops parsing with a brace error a dozen lines away.
    ///
    /// That is not hypothetical: it shipped, and the sign-in silently never
    /// ran because the script died at parse time before emitting a single
    /// marker.
    /// No two members of an embedded C# class may share a name and parameter
    /// list.
    ///
    /// The `Add-Type` blocks in the PowerShell assets are compiled at run
    /// time, so a duplicate is not a parse error here but a crash there --
    /// "Type 'Fg' already defines a member called 'Handle' with the same
    /// parameter types" -- and the script dies before emitting a single
    /// marker. C# does not overload on return type, so adding a `long
    /// Handle()` beside an `IntPtr Handle()` breaks the whole file.
    ///
    /// That has happened, which is why this exists. Nothing in a Linux build
    /// compiles this C#, so without a check like it the first sign is a
    /// failed sign-in on someone's desk.
    #[test]
    fn embedded_csharp_has_no_duplicate_members() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/scripts");
        for entry in std::fs::read_dir(&dir).expect("assets/scripts exists") {
            let path = entry.expect("readable entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("ps1") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("readable script");
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();

            let mut seen: std::collections::HashMap<(String, String), usize> =
                std::collections::HashMap::new();
            let mut in_csharp = false;
            for (i, line) in text.lines().enumerate() {
                let t = line.trim();
                // The heredocs holding C# open with `Add-Type @'` and close
                // with a lone `'@`.
                if t.starts_with("Add-Type @'") {
                    in_csharp = true;
                    seen.clear();
                    continue;
                }
                if in_csharp && t == "'@" {
                    in_csharp = false;
                    continue;
                }
                if !in_csharp || !t.starts_with("public static ") {
                    continue;
                }
                let Some((before, after)) = t["public static ".len()..].split_once('(') else {
                    continue;
                };
                // Last token before the paren is the member name; anything
                // ahead of it is the return type and modifiers like `extern`.
                let Some(member) = before.split_whitespace().next_back() else {
                    continue;
                };
                let params = after.split(')').next().unwrap_or("").trim().to_string();
                let key = (member.to_string(), params);
                if let Some(first) = seen.get(&key) {
                    panic!(
                        "{name}:{} declares '{}' again, already declared at line {}. \
                         C# does not overload on return type, so Add-Type will refuse \
                         the whole class at run time and the script will die before \
                         producing any output.",
                        i + 1,
                        key.0,
                        first
                    );
                }
                seen.insert(key, i + 1);
            }
        }
    }

    #[test]
    fn the_shipped_powershell_is_ascii_only() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/scripts");
        let mut checked = 0;
        for entry in std::fs::read_dir(&dir).expect("assets/scripts exists") {
            let path = entry.expect("readable entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("ps1") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("readable script");
            for (i, line) in text.lines().enumerate() {
                if let Some(ch) = line.chars().find(|c| !c.is_ascii()) {
                    panic!(
                        "{}:{} contains non-ASCII {:?} (U+{:04X}). Windows PowerShell \
                         reads these files as Windows-1252, where such bytes can act \
                         as string delimiters and break parsing. Use ASCII.",
                        path.file_name().unwrap_or_default().to_string_lossy(),
                        i + 1,
                        ch,
                        ch as u32
                    );
                }
            }
            checked += 1;
        }
        assert!(checked > 0, "no .ps1 files found under {}", dir.display());
    }

    #[test]
    fn the_shipped_file_keeps_the_automatic_sign_in_off() {
        // Typing a domain password into an identity provider is its own
        // opt-in, on top of the feature gate. The shipped file must hand it
        // to nobody.
        let f = load();
        assert!(!f.fed_auth.auto_sign_in, "auto_sign_in must ship false");
        assert!(!f.fed_auth.auto_sign_in_for("any.user"));
    }

    #[test]
    fn the_automatic_sign_in_has_its_own_allow_list() {
        // The point of the split: hand everyone the refresh, hand the
        // keystroke automation to a named few.
        let f: Features = serde_json::from_str(
            r#"{"fed_auth":{"enabled":true,"allowed_users":["*"],
                 "auto_sign_in":true,"auto_sign_in_allowed_users":["conra"]}}"#,
        )
        .expect("parses");
        assert!(f.fed_auth_enabled_for("someone.else"), "everyone gets the refresh");
        assert!(
            !f.fed_auth.auto_sign_in_for("someone.else"),
            "but not the automation"
        );
        assert!(f.fed_auth.auto_sign_in_for("conra"));
        assert!(f.fed_auth.auto_sign_in_for("CONRA"), "case-insensitive");
    }

    #[test]
    fn the_automatic_sign_in_needs_the_refresh_gate_as_well() {
        // On the sign-in list but not the refresh one: nothing to sign in for.
        let f: Features = serde_json::from_str(
            r#"{"fed_auth":{"enabled":true,"allowed_users":[],
                 "auto_sign_in":true,"auto_sign_in_allowed_users":["conra"]}}"#,
        )
        .expect("parses");
        assert!(!f.fed_auth.auto_sign_in_for("conra"));
    }

    #[test]
    fn the_master_switch_still_overrides_the_sign_in_list() {
        // One place to turn the automation off site-wide without editing the
        // list, mirroring how `enabled` sits above `allowed_users`.
        let f: Features = serde_json::from_str(
            r#"{"fed_auth":{"enabled":true,"allowed_users":["*"],
                 "auto_sign_in":false,"auto_sign_in_allowed_users":["*"]}}"#,
        )
        .expect("parses");
        assert!(f.fed_auth_enabled_for("conra"));
        assert!(!f.fed_auth.auto_sign_in_for("conra"));
    }

    #[test]
    fn the_shipped_sign_in_list_is_empty() {
        let f = load();
        assert!(
            f.fed_auth.auto_sign_in_allowed_users.is_empty(),
            "auto_sign_in_allowed_users must ship empty"
        );
    }

    #[test]
    fn the_automatic_sign_in_needs_the_feature_gate_too() {
        // auto_sign_in alone must not switch anything on: without `enabled`
        // and a named user there is no refresh to sign in for.
        let flag_only: Features =
            serde_json::from_str(r#"{"fed_auth":{"auto_sign_in":true}}"#).expect("parses");
        assert!(!flag_only.fed_auth.auto_sign_in_for("bconrad"));

        let gated_only: Features = serde_json::from_str(
            r#"{"fed_auth":{"enabled":true,"allowed_users":["bconrad"]}}"#,
        )
        .expect("parses");
        assert!(
            gated_only.fed_auth_enabled_for("bconrad"),
            "the refresh itself is on"
        );
        assert!(
            !gated_only.fed_auth.auto_sign_in_for("bconrad"),
            "but the sign-in is not"
        );

        // Still not enough without the sign-in list -- see
        // `the_automatic_sign_in_has_its_own_allow_list`.
        let all: Features = serde_json::from_str(
            r#"{"fed_auth":{"enabled":true,"allowed_users":["bconrad"],"auto_sign_in":true}}"#,
        )
        .expect("parses");
        assert!(!all.fed_auth.auto_sign_in_for("bconrad"));
    }

    #[test]
    fn the_focus_guard_and_vault_target_are_never_empty() {
        // A blank title match would disable the check that keeps the password
        // out of the wrong window; a blank target would read whatever is
        // first in the vault. Both fall back rather than going quiet.
        let blank: Features = serde_json::from_str(
            r#"{"fed_auth":{"browser_title_match":"  ","credential_target":" "}}"#,
        )
        .expect("parses");
        assert_eq!(blank.fed_auth.resolved_title_match(), "okta|sign in|verify");
        assert_eq!(blank.fed_auth.resolved_credential_target(), "ec2-manager-fed");
        assert!(!load().fed_auth.resolved_title_match().is_empty());
        assert!(!load().fed_auth.resolved_credential_target().is_empty());
    }

    #[test]
    fn chrome_always_gets_a_new_window_unless_told_otherwise() {
        // Without it, an already-running Chrome opens a tab in some existing
        // window and the sign-in waits for a foreground page that never
        // comes forward.
        let blank: Features =
            serde_json::from_str(r#"{"fed_auth":{"chrome_args":"  "}}"#).expect("parses");
        assert_eq!(blank.fed_auth.resolved_chrome_args(), "--new-window");
        assert_eq!(load().fed_auth.resolved_chrome_args(), "--new-window");

        let custom: Features = serde_json::from_str(
            r#"{"fed_auth":{"chrome_args":["--new-window","--profile-directory=Profile 1"]}}"#,
        )
        .expect("parses");
        assert_eq!(
            custom.fed_auth.resolved_chrome_args(),
            "--new-window --profile-directory=Profile 1"
        );
    }

    #[test]
    fn the_mfa_step_accepts_its_own_window_but_never_an_empty_pattern() {
        // Okta Verify owns the confirm prompt in a separate process, so the
        // chrome-only guard has to widen for that one step. A blank pattern
        // would match everything and remove the check, so it falls back.
        let blank: Features =
            serde_json::from_str(r#"{"fed_auth":{"mfa_process_match":"  "}}"#).expect("parses");
        assert_eq!(blank.fed_auth.resolved_mfa_process_match(), "chrome|okta");
        assert!(!load().fed_auth.resolved_mfa_process_match().is_empty());

        let custom: Features = serde_json::from_str(
            r#"{"fed_auth":{"mfa_process_match":["chrome","OktaVerify"]}}"#,
        )
        .expect("parses");
        assert_eq!(custom.fed_auth.resolved_mfa_process_match(), "chrome|OktaVerify");
    }

    #[test]
    fn the_focus_guard_takes_several_title_fragments() {
        // The sign-in walks activation -> username -> password -> MFA, and
        // those pages do not share a title. One fragment matching the first
        // page aborted the run on a later one, which is the bug this fixes.
        let list: Features = serde_json::from_str(
            r#"{"fed_auth":{"browser_title_match":["Sign In","Verify"]}}"#,
        )
        .expect("parses");
        assert_eq!(list.fed_auth.resolved_title_match(), "Sign In|Verify");

        // A single string still works — an existing config must not break.
        let one: Features =
            serde_json::from_str(r#"{"fed_auth":{"browser_title_match":"Sign In"}}"#)
                .expect("parses");
        assert_eq!(one.fed_auth.resolved_title_match(), "Sign In");

        // As does the comma-separated spelling, and blanks are dropped rather
        // than becoming an empty fragment that matches everything.
        let csv: Features = serde_json::from_str(
            r#"{"fed_auth":{"browser_title_match":"Sign In, ,Verify"}}"#,
        )
        .expect("parses");
        assert_eq!(csv.fed_auth.resolved_title_match(), "Sign In|Verify");
    }

    #[test]
    fn the_shipped_title_fragments_cover_the_whole_sign_in() {
        // Guards the shipped list against being narrowed back to one value.
        let shipped = load().fed_auth.resolved_title_match();
        for frag in ["okta", "sign in", "verify"] {
            assert!(
                shipped.contains(frag),
                "shipped browser_title_match should cover '{frag}': {shipped}"
            );
        }
    }

    #[test]
    fn the_fed_command_falls_back_to_fed_up() {
        let f: Features = serde_json::from_str("{}").expect("parses");
        assert_eq!(f.fed_auth.resolved_command(), vec!["fed", "up"]);
        // Blank entries are dropped, not passed through as empty argv slots.
        let blanks: Features =
            serde_json::from_str(r#"{"fed_auth":{"command":["  ",""]}}"#).expect("parses");
        assert_eq!(blanks.fed_auth.resolved_command(), vec!["fed", "up"]);
        let custom: Features =
            serde_json::from_str(r#"{"fed_auth":{"command":["fed","up","--profile","x"]}}"#)
                .expect("parses");
        assert_eq!(
            custom.fed_auth.resolved_command(),
            vec!["fed", "up", "--profile", "x"]
        );
    }

    #[test]
    fn zero_timings_mean_use_the_defaults() {
        let f: Features = serde_json::from_str("{}").expect("parses");
        assert_eq!(f.fed_auth.retry_policy(), crate::fed_auth::RetryPolicy::default());
        let custom: Features = serde_json::from_str(
            r#"{"fed_auth":{"retry_interval_secs":30,"retry_window_secs":0}}"#,
        )
        .expect("parses");
        let p = custom.fed_auth.retry_policy();
        assert_eq!(p.interval, std::time::Duration::from_secs(30));
        assert_eq!(
            p.window,
            crate::fed_auth::RetryPolicy::default().window,
            "0 keeps the default rather than meaning 'never retry'"
        );
    }


    #[test]
    fn vault_iam_delete_follows_its_own_list() {
        let f: Features = serde_json::from_str(
            r#"{"vault_iam":{"allowed_users":["*"],"delete_allowed_users":["bconrad"]}}"#,
        )
        .expect("should parse");
        assert!(f.vault_iam_delete_enabled_for("bconrad"));
        assert!(f.vault_iam_delete_enabled_for("BConrad"));
        assert!(
            !f.vault_iam_delete_enabled_for("someone.else"),
            "the create wildcard must not grant delete"
        );
    }

    #[test]
    fn vault_iam_delete_requires_create_access_too() {
        // On the delete list but not the create list: nothing to delete from.
        let f: Features = serde_json::from_str(
            r#"{"vault_iam":{"allowed_users":[],"delete_allowed_users":["bconrad"]}}"#,
        )
        .expect("should parse");
        assert!(!f.vault_iam_delete_enabled_for("bconrad"));
    }

    #[test]
    fn vault_iam_delete_fails_closed() {
        assert!(!Features::default().vault_iam_delete_enabled_for("bconrad"));
        let f: Features = serde_json::from_str("{}").expect("should parse");
        assert!(!f.vault_iam_delete_enabled_for("bconrad"));
    }

    #[test]
    fn git_scripts_follow_the_allow_list() {
        let f: Features =
            serde_json::from_str(r#"{"personal_scripts":{"allowed_users":["bconrad"]}}"#)
                .expect("should parse");
        assert!(f.git_scripts_enabled_for("bconrad"));
        assert!(f.git_scripts_enabled_for("BConrad")); // case-insensitive
        assert!(!f.git_scripts_enabled_for("someone.else"));
        assert!(!f.git_scripts_enabled_for("")); // unknown user → off
    }

    #[test]
    fn git_scripts_wildcard_and_empty_list() {
        let all: Features =
            serde_json::from_str(r#"{"personal_scripts":{"allowed_users":["*"]}}"#)
                .expect("should parse");
        assert!(all.git_scripts_enabled_for("anyone"));

        let none: Features = serde_json::from_str(r#"{"personal_scripts":{"allowed_users":[]}}"#)
            .expect("should parse");
        assert!(!none.git_scripts_enabled_for("bconrad"));
    }

    /// Fails closed: a build without the section gives nobody the git setup.
    #[test]
    fn git_scripts_missing_section_defaults_off() {
        let f: Features = serde_json::from_str("{}").expect("should parse");
        assert!(!f.git_scripts_enabled_for("bconrad"));
        assert_eq!(f.git_host(), "github.com");
    }

    #[test]
    fn git_host_defaults_and_overrides() {
        let f: Features = serde_json::from_str("{}").expect("should parse");
        assert_eq!(f.git_host(), "github.com");
        let f: Features =
            serde_json::from_str(r#"{"personal_scripts":{"git_host":"git.internal"}}"#)
                .expect("should parse");
        assert_eq!(f.git_host(), "git.internal");
        // Blank falls back rather than yielding an empty host.
        let f: Features =
            serde_json::from_str(r#"{"personal_scripts":{"git_host":"  "}}"#).expect("should parse");
        assert_eq!(f.git_host(), "github.com");
    }

    /// Default scripts reach allow-listed users only.
    #[test]
    fn default_scripts_gated_on_the_allow_list() {
        let f: Features = serde_json::from_str(
            r#"{"personal_scripts":{"allowed_users":["bconrad"],
                "default_scripts":[{"name":"Re-clone","hotkey":"Ctrl+1","body":"echo hi"}]}}"#,
        )
        .expect("should parse");
        let scripts = f.default_scripts_for("bconrad");
        assert_eq!(scripts.len(), 1);
        assert_eq!(scripts[0].hotkey, "Ctrl+1");
        assert!(f.default_scripts_for("someone.else").is_empty());
    }

    #[test]
    fn alerts_missing_section_defaults_off() {
        // A missing `alerts` section means an empty allow-list, which hides
        // the button regardless of what credentials happen to resolve — this
        // asserts the allow-list gate specifically, with a deliberately
        // complete auth, so it can't pass for the wrong reason (see
        // `alerts_hidden_when_credentials_do_not_resolve` for that half).
        let f: Features = serde_json::from_str("{}").expect("should parse");
        assert!(!f.alerts_visible_for("bconrad", &complete_alerts_auth()));
    }

    #[test]
    fn reaper_ships_disabled_and_with_nobody_allowed() {
        let f = Features::default();
        assert!(!f.reaper.enabled);
        assert!(f.reaper.allowed_users.is_empty());
        assert!(!f.reaper_enabled_for("anyone"));
    }

    #[test]
    fn reaper_needs_enabled_and_the_allow_list_and_a_schedule() {
        let mut f = Features::default();
        f.reaper.allowed_users = vec!["bconrad".to_string()];
        assert!(!f.reaper_enabled_for("bconrad"), "enabled is still false");

        f.reaper.enabled = true;
        assert!(f.reaper_enabled_for("bconrad"));
        assert!(f.reaper_enabled_for("BConrad"), "match is case-insensitive");
        assert!(!f.reaper_enabled_for("someone_else"));
        assert!(!f.reaper_enabled_for(""), "a missing username fails closed");
    }

    #[test]
    fn a_wildcard_does_not_open_reaper_to_everyone() {
        // Every other allow-list honours "*". This one must not: running
        // `compose down` on production is not a site-wide default.
        let mut f = Features::default();
        f.reaper.enabled = true;
        f.reaper.allowed_users = vec!["*".to_string()];
        assert!(!f.reaper_enabled_for("anyone"));
    }

    #[test]
    fn more_than_one_allowed_user_is_detectable() {
        // Nothing arbitrates two machines acting on one alert, so the caller
        // logs a warning. The list is single-entry by policy.
        let mut f = Features::default();
        f.reaper.allowed_users = vec!["a".to_string()];
        assert!(!f.reaper.has_multiple_users());
        f.reaper.allowed_users.push("b".to_string());
        assert!(f.reaper.has_multiple_users());
    }

    #[test]
    fn the_shipped_features_json_keeps_reaper_dark_and_secret_free() {
        let f = load();
        assert!(!f.reaper.enabled);
        assert!(f.reaper.allowed_users.is_empty());
        // The load-bearing gate: a blank *_contains rule matches nothing
        // (see `contains_ci`), which is what makes shipping the armed code
        // path safe even with `enabled` flipped by hand.
        // Nothing else in this test actually exercises that guarantee.
        assert!(f.reaper.alertname_contains.trim().is_empty());
        assert!(f.reaper.app_contains.trim().is_empty());
        assert!(f.reaper.message_contains.trim().is_empty());
        // The JSM schedule id, Atlassian account id, cloud id, email and API
        // token are no longer fields anywhere in `Features` at all — see
        // `the_shipped_features_json_carries_no_jsm_or_opsgenie_credential_key`
        // below, which pins that they cannot even be *present* in the JSON.
    }

    #[test]
    fn the_shipped_features_json_carries_no_jsm_or_opsgenie_credential_key() {
        // The five JSM/Opsgenie values (Atlassian email, API token, cloud id,
        // schedule id, account id) must be resolvable ONLY from Windows
        // Credential Manager / the environment (see `jsm_auth`) — never from
        // this committed file. Walked structurally over the parsed JSON
        // rather than grepped as text, so a key nested anywhere still fails
        // the build, and so this cannot be fooled by the same words
        // appearing in plain English inside the `_alerts_comment` /
        // `_reaper_comment` strings (which they deliberately still do, to
        // point an admin at Credential Manager).
        let value: serde_json::Value = serde_json::from_str(&bundled_features())
            .expect("assets/features.json parses as JSON");

        fn walk(v: &serde_json::Value, forbidden: &[&str], found: &mut Vec<String>) {
            match v {
                serde_json::Value::Object(map) => {
                    for (k, val) in map {
                        if forbidden.contains(&k.as_str()) {
                            found.push(k.clone());
                        }
                        walk(val, forbidden, found);
                    }
                }
                serde_json::Value::Array(arr) => {
                    for item in arr {
                        walk(item, forbidden, found);
                    }
                }
                _ => {}
            }
        }

        let forbidden = ["cloud_id", "email", "token", "schedule_id", "account_id"];
        let mut found = Vec::new();
        walk(&value, &forbidden, &mut found);
        assert!(
            found.is_empty(),
            "assets/features.json must not carry any of {forbidden:?} as a JSON key \
             (all five JSM/Opsgenie values live in Windows Credential Manager only); \
             found: {found:?}"
        );
    }
}

#[cfg(test)]
mod pingdom_feature_tests {
    use super::*;

    fn armed() -> PingdomFeature {
        PingdomFeature {
            enabled: true,
            allowed_users: vec!["bconrad".to_string()],
            ..PingdomFeature::default()
        }
    }

    #[test]
    fn the_shipped_pingdom_block_is_closed() {
        // Same posture as every other gate here: arming is a deliberate
        // edit, never something a pull turns on for a whole site.
        let shipped: Features = serde_json::from_str(&bundled_features()).expect("parses");
        assert!(!shipped.pingdom.enabled, "pingdom must ship disabled");
        assert!(
            shipped.pingdom.allowed_users.is_empty(),
            "pingdom must ship with an empty allow-list"
        );
    }

    #[test]
    fn a_wildcard_never_arms_pingdom() {
        // `"*"` is not honoured, for the same reason reaper refuses it: this
        // acknowledges a live page and rings a phone unattended, and a
        // site-wide wildcard must not authorise that by accident.
        let wild = PingdomFeature {
            enabled: true,
            allowed_users: vec!["*".to_string()],
            ..PingdomFeature::default()
        };
        assert!(!wild.is_allowed_user("anyone"));
        assert!(!wild.is_allowed_user("bconrad"));
    }

    #[test]
    fn the_gate_needs_both_the_switch_and_the_name() {
        assert!(armed().is_allowed_user("bconrad"));
        assert!(armed().is_allowed_user("BConrad"), "case-insensitive");
        assert!(!armed().is_allowed_user("someone-else"));

        let off = PingdomFeature { enabled: false, ..armed() };
        assert!(!off.is_allowed_user("bconrad"), "the switch still gates it");
    }

    #[test]
    fn an_empty_user_never_matches() {
        // `current_os_user()` can come back blank, and a blank name must not
        // match a blank entry left in the list.
        let blank_entry = PingdomFeature {
            enabled: true,
            allowed_users: vec!["".to_string(), "   ".to_string()],
            ..PingdomFeature::default()
        };
        assert!(!blank_entry.is_allowed_user(""));
        assert!(!blank_entry.is_allowed_user("   "));
        assert!(!armed().is_allowed_user(""));
    }

    #[test]
    fn a_zero_tunable_means_the_default_not_no_wait_at_all() {
        // A missing section deserializes to all-zero. Zero must not mean
        // "escalate immediately" or "poll in a tight loop".
        let d = PingdomFeature::default();
        assert_eq!(d.watch_window(), std::time::Duration::from_secs(600));
        assert_eq!(d.poll_interval(), std::time::Duration::from_secs(30));
        assert_eq!(d.alerts_per_poll(), 10);

        let set = PingdomFeature {
            watch_mins: 3,
            poll_secs: 15,
            fetch_count: 25,
            ..PingdomFeature::default()
        };
        assert_eq!(set.watch_window(), std::time::Duration::from_secs(180));
        assert_eq!(set.poll_interval(), std::time::Duration::from_secs(15));
        assert_eq!(set.alerts_per_poll(), 25);
    }

    #[test]
    fn the_bundled_file_carries_a_pingdom_block() {
        assert!(
            bundled_features().contains("\"pingdom\""),
            "assets/features.json must carry a pingdom block"
        );
    }

    #[test]
    fn a_malformed_features_file_leaves_pingdom_dark() {
        // Fail closed: a JSON typo must not arm an unattended ack-and-page.
        let missing: Features = serde_json::from_str("{}").expect("parses");
        assert!(!missing.pingdom.enabled);
        assert!(!missing.pingdom_enabled_for("bconrad"));
    }

    /// Ships prioritising nothing, and a features.json nobody can parse must
    /// land in the same place.
    #[test]
    fn resources_defaults_to_no_priority_list() {
        assert!(Features::default()
            .resources
            .priority_target_groups
            .is_empty());
    }

    /// The list is read as written; the app lower-cases at match time, not at
    /// parse time, so a logged value is the one the admin typed.
    #[test]
    fn the_priority_list_is_read_from_the_file() {
        let raw = r#"{
            "allow_delete_user": false,
            "primary_bastion_filter": "bastion",
            "secondary_bastion_filter": "bastion",
            "resources": { "priority_target_groups": ["app-web", "APP-Api"] }
        }"#;
        let features: Features = serde_json::from_str(raw).expect("parses");
        assert_eq!(
            features.resources.priority_target_groups,
            vec!["app-web".to_string(), "APP-Api".to_string()]
        );
    }

    /// A features.json with no `resources` block at all is the shipped state
    /// and must parse.
    #[test]
    fn a_file_with_no_resources_block_still_parses() {
        let raw = r#"{
            "allow_delete_user": false,
            "primary_bastion_filter": "bastion",
            "secondary_bastion_filter": "bastion"
        }"#;
        let features: Features = serde_json::from_str(raw).expect("parses");
        assert!(features.resources.priority_target_groups.is_empty());
    }
}

#[cfg(test)]
mod unhealthy_host_feature_tests {
    use super::*;

    fn armed() -> UnhealthyHostFeature {
        UnhealthyHostFeature {
            enabled: true,
            allowed_users: vec!["bconrad".to_string()],
            ..UnhealthyHostFeature::default()
        }
    }

    #[test]
    fn the_shipped_unhealthy_host_block_is_closed() {
        let shipped: Features = serde_json::from_str(&bundled_features()).expect("parses");
        assert!(!shipped.unhealthy_host.enabled, "unhealthy_host must ship disabled");
        assert!(
            shipped.unhealthy_host.allowed_users.is_empty(),
            "unhealthy_host must ship with an empty allow-list"
        );
        // The rules the feature needs to be useful ship filled in; only the
        // gates ship closed.
        assert_eq!(shipped.unhealthy_host.message_contains, "UnHealthyHostCount");
        assert_eq!(shipped.unhealthy_host.vault_tg_contains, "vault");
        assert_eq!(shipped.unhealthy_host.ack_wait_mins, 7);
        assert_eq!(shipped.unhealthy_host.after_terminate_mins, 10);
        assert_eq!(shipped.unhealthy_host.after_refresh_mins, 20);
        assert_eq!(shipped.unhealthy_host.vault_retry_mins, 7);
        assert_eq!(shipped.unhealthy_host.insurance_window_mins, 60);
    }

    #[test]
    fn a_wildcard_never_arms_unhealthy_host() {
        let star = UnhealthyHostFeature {
            allowed_users: vec!["*".to_string()],
            ..armed()
        };
        assert!(!star.is_allowed_user("bconrad"));
        assert!(armed().is_allowed_user("BCONRAD"), "case-insensitive like every gate");
        assert!(!armed().is_allowed_user("someone-else"));
        let off = UnhealthyHostFeature { enabled: false, ..armed() };
        assert!(!off.is_allowed_user("bconrad"), "enabled is required as well");
    }

    #[test]
    fn zero_tunables_mean_the_defaults_never_zero() {
        let d = UnhealthyHostFeature::default();
        assert_eq!(d.ack_wait(), std::time::Duration::from_secs(7 * 60));
        assert_eq!(d.after_terminate(), std::time::Duration::from_secs(10 * 60));
        assert_eq!(d.after_refresh(), std::time::Duration::from_secs(20 * 60));
        assert_eq!(d.vault_retry(), std::time::Duration::from_secs(7 * 60));
        assert_eq!(d.insurance_window(), std::time::Duration::from_secs(60 * 60));
        assert_eq!(d.poll_interval(), std::time::Duration::from_secs(30));
        assert_eq!(d.alerts_per_poll(), 10);

        let set = UnhealthyHostFeature {
            ack_wait_mins: 3,
            after_terminate_mins: 4,
            vault_retry_mins: 5,
            insurance_window_mins: 90,
            poll_secs: 15,
            fetch_count: 25,
            ..armed()
        };
        assert_eq!(set.ack_wait(), std::time::Duration::from_secs(3 * 60));
        assert_eq!(set.after_terminate(), std::time::Duration::from_secs(4 * 60));
        assert_eq!(set.vault_retry(), std::time::Duration::from_secs(5 * 60));
        assert_eq!(set.insurance_window(), std::time::Duration::from_secs(90 * 60));
        assert_eq!(set.poll_interval(), std::time::Duration::from_secs(15));
        assert_eq!(set.alerts_per_poll(), 25);
    }

    #[test]
    fn a_malformed_features_file_leaves_unhealthy_host_dark() {
        let missing: Features = serde_json::from_str("{}").expect("parses");
        assert!(!missing.unhealthy_host.enabled);
        assert!(!missing.unhealthy_host_enabled_for("bconrad"));
        assert!(!Features::default().unhealthy_host_enabled_for("bconrad"));
    }

    #[test]
    fn more_than_one_user_is_reported() {
        assert!(!armed().has_multiple_users());
        let two = UnhealthyHostFeature {
            allowed_users: vec!["a".to_string(), "b".to_string()],
            ..armed()
        };
        assert!(two.has_multiple_users());
    }
}

#[cfg(test)]
mod instance_age_feature_tests {
    use super::*;

    #[test]
    fn the_instance_age_gate_needs_enabled_and_the_list_and_never_honours_a_wildcard() {
        let mut cfg = InstanceAgeFeature {
            allowed_users: vec!["bconrad".to_string()],
            ..Default::default()
        };
        // Listed but not enabled: may read the log, may not run.
        assert!(cfg.is_listed_user("bconrad"));
        assert!(!cfg.is_allowed_user("bconrad"));

        cfg.enabled = true;
        assert!(cfg.is_allowed_user("bconrad"));
        assert!(cfg.is_allowed_user("BCONRAD"), "the list is case-insensitive");
        assert!(!cfg.is_allowed_user("someone-else"));
        assert!(!cfg.is_allowed_user(""), "an unknown user is on no list");

        let wild = InstanceAgeFeature {
            enabled: true,
            allowed_users: vec!["*".to_string()],
            ..Default::default()
        };
        assert!(
            !wild.is_allowed_user("bconrad"),
            "'*' must not arm a watcher that terminates instances"
        );
        assert!(!wild.is_listed_user("bconrad"));
    }

    #[test]
    fn an_empty_or_blank_application_list_names_nobody() {
        assert!(!InstanceAgeFeature::default().names_any_app());
        let blank = InstanceAgeFeature {
            applications: vec!["   ".to_string()],
            ..Default::default()
        };
        assert!(
            !blank.names_any_app(),
            "a blank entry is a substring of everything and must not arm the watcher"
        );
        let named = InstanceAgeFeature {
            applications: vec!["cassandra".to_string()],
            ..Default::default()
        };
        assert!(named.names_any_app());
    }

    #[test]
    fn every_instance_age_window_falls_back_to_its_default_rather_than_zero() {
        // A missing section deserializes every tunable to zero. Zero must never
        // mean "at once" for a feature whose next step is a terminate.
        let cfg = InstanceAgeFeature::default();
        assert_eq!(cfg.retry_window(), std::time::Duration::from_secs(20 * 60));
        assert_eq!(
            cfg.recent_terminate_window(),
            std::time::Duration::from_secs(24 * 60 * 60)
        );
        assert_eq!(cfg.poll_interval(), std::time::Duration::from_secs(30));
        assert_eq!(cfg.alerts_per_poll(), 10);

        let set = InstanceAgeFeature {
            retry_window_mins: 5,
            recent_terminate_hours: 6,
            poll_secs: 15,
            fetch_count: 25,
            ..Default::default()
        };
        assert_eq!(set.retry_window(), std::time::Duration::from_secs(5 * 60));
        assert_eq!(
            set.recent_terminate_window(),
            std::time::Duration::from_secs(6 * 60 * 60)
        );
        assert_eq!(set.poll_interval(), std::time::Duration::from_secs(15));
        assert_eq!(set.alerts_per_poll(), 25);
    }

    #[test]
    fn two_names_on_the_instance_age_list_are_reported_as_such() {
        // Two machines watching one feed would both acknowledge and both
        // terminate — the same hazard unhealthy_host warns about at startup.
        let one = InstanceAgeFeature {
            allowed_users: vec!["bconrad".to_string(), "  ".to_string()],
            ..Default::default()
        };
        assert!(!one.has_multiple_users());
        let two = InstanceAgeFeature {
            allowed_users: vec!["bconrad".to_string(), "someone".to_string()],
            ..Default::default()
        };
        assert!(two.has_multiple_users());
    }

    #[test]
    fn the_shipped_instance_age_section_is_closed() {
        // `bundled_features()` is private, and this test lives in the same module
        // — which is how every other shipped-config test in this file reads the
        // compiled-in JSON. There is no `Features::bundled()`.
        let features: Features =
            serde_json::from_str(&bundled_features()).expect("the bundled features.json parses");
        assert!(!features.instance_age.enabled, "ships disabled");
        assert!(
            features.instance_age.allowed_users.is_empty(),
            "ships with nobody on the list"
        );
        assert!(
            !features.instance_age.names_any_app(),
            "ships naming no application, so the matcher claims nothing"
        );
        assert_eq!(features.instance_age.vault_name_contains, "vault");
        assert!(!features.instance_age_enabled_for("bconrad"));
    }
}

#[cfg(test)]
mod log_visibility_gate_tests {
    use super::*;

    /// Being on the list is what decides whether a user sees a watcher's log
    /// lines — **not** whether the watcher is armed. A listed user with the
    /// feature switched off still needs the startup line that says so.
    #[test]
    fn a_listed_user_sees_the_lines_even_with_the_feature_disabled() {
        let off = ReaperFeature {
            enabled: false,
            allowed_users: vec!["bconrad".to_string()],
            ..ReaperFeature::default()
        };
        // Reaper's `enabled` check lives on `Features`, not on the feature
        // struct, so the run gate is asked there.
        let features = Features { reaper: off.clone(), ..Features::default() };
        assert!(!features.reaper_enabled_for("bconrad"), "disabled, so it must not run");
        assert!(off.is_listed_user("bconrad"), "but the person it is for still reads its log");
        assert!(off.is_listed_user("BCONRAD"), "case-insensitive, like every gate here");
        assert!(!off.is_listed_user("someone-else"));
        assert!(!off.is_listed_user("   "));
    }

    #[test]
    fn a_wildcard_names_nobody() {
        // `"*"` is not honoured by these watchers' own gates, so it must not
        // become a way to read their output either.
        let star = PingdomFeature {
            enabled: true,
            allowed_users: vec!["*".to_string()],
            ..PingdomFeature::default()
        };
        assert!(!star.is_listed_user("bconrad"));

        let empty = UnhealthyHostFeature {
            enabled: true,
            ..UnhealthyHostFeature::default()
        };
        assert!(!empty.is_listed_user("bconrad"), "an empty list names nobody");
    }

    #[test]
    fn each_watcher_answers_for_its_own_list() {
        // Three independent lists: being on one must not reveal another's
        // output.
        let reaper = ReaperFeature {
            allowed_users: vec!["alice".to_string()],
            ..ReaperFeature::default()
        };
        let pingdom = PingdomFeature {
            allowed_users: vec!["bob".to_string()],
            ..PingdomFeature::default()
        };
        let uh = UnhealthyHostFeature {
            allowed_users: vec!["carol".to_string()],
            ..UnhealthyHostFeature::default()
        };
        assert!(reaper.is_listed_user("alice") && !pingdom.is_listed_user("alice") && !uh.is_listed_user("alice"));
        assert!(!reaper.is_listed_user("bob") && pingdom.is_listed_user("bob") && !uh.is_listed_user("bob"));
        assert!(!reaper.is_listed_user("carol") && !pingdom.is_listed_user("carol") && uh.is_listed_user("carol"));
    }
}

#[cfg(test)]
mod os_identity_tests {
    use super::*;

    /// **The whole point of `current_os_user`.** Every `allowed_users` gate
    /// compares against this string, so anything that can set it can arm
    /// every feature those lists guard. It used to read `%USERNAME%` /
    /// `$USER`, and `set USERNAME=someone-on-the-list` was enough to turn on
    /// the alert watchers, the Jira button and the remediation controls.
    ///
    /// Setting the environment here must therefore change nothing. This is a
    /// process-wide mutation, so it is deliberately **one** test rather than
    /// several that would race under the parallel runner.
    #[test]
    fn the_username_does_not_come_from_the_environment() {
        let real = current_os_user();

        // SAFETY: single-threaded within this test, and the value is
        // restored below. The assertion is precisely that nothing reads it.
        unsafe {
            std::env::set_var("USER", "spoofed-user");
            std::env::set_var("USERNAME", "spoofed-user");
        }
        let after = current_os_user();
        unsafe {
            std::env::remove_var("USER");
            std::env::remove_var("USERNAME");
        }
        let with_none = current_os_user();

        assert_eq!(after, real, "the environment must not change who we are");
        assert_ne!(after, "spoofed-user", "the spoofed name must never be adopted");
        assert_eq!(with_none, real, "and removing it must not change it either");
    }

    /// A name that could not be determined matches no list, so a failed
    /// lookup closes every gate rather than opening one.
    #[test]
    fn an_unknown_user_is_on_no_list() {
        assert!(!user_in_list(&["bconrad".to_string()], ""));
        assert!(!user_in_list(&["bconrad".to_string()], "   "));
        assert!(!names_user(&["bconrad".to_string()], ""));
        assert!(!names_user(&["bconrad".to_string()], "   "));
        // Even a wildcard, which `user_in_list` otherwise honours: an
        // unidentified caller is not "everyone".
        assert!(!user_in_list(&["*".to_string()], ""));
    }
}

#[cfg(test)]
mod grafana_feature_tests {
    use super::*;

    #[test]
    fn the_grafana_gate_needs_enabled_and_the_list_and_never_honours_a_wildcard() {
        let mut cfg = GrafanaFeature {
            allowed_users: vec!["bconrad".to_string()],
            ..Default::default()
        };
        assert!(cfg.is_listed_user("bconrad"));
        assert!(!cfg.is_allowed_user("bconrad"), "listed but not enabled");
        cfg.enabled = true;
        assert!(cfg.is_allowed_user("BCONRAD"), "case-insensitive");
        assert!(!cfg.is_allowed_user("someone-else"));
        assert!(!cfg.is_allowed_user(""), "an unknown user is on no list");

        let wild = GrafanaFeature {
            enabled: true,
            allowed_users: vec!["*".to_string()],
            ..Default::default()
        };
        assert!(!wild.is_allowed_user("bconrad"), "'*' is not honoured");
        assert!(!wild.is_listed_user("bconrad"), "'*' does not open the log either");
    }

    #[test]
    fn a_blank_title_entry_does_not_count_as_naming_a_title() {
        assert!(!GrafanaFeature::default().names_any_title());
        let blank = GrafanaFeature {
            title_contains: vec!["".to_string(), "  ".to_string()],
            ..Default::default()
        };
        assert!(!blank.names_any_title());
        let named = GrafanaFeature {
            title_contains: vec!["".to_string(), "Grafana-Missing-Qualys-Info".to_string()],
            ..Default::default()
        };
        assert!(named.names_any_title());
    }

    #[test]
    fn every_grafana_window_falls_back_to_its_default_rather_than_zero() {
        let cfg = GrafanaFeature::default();
        assert_eq!(cfg.settle_window().as_secs(), 12 * 60);
        assert_eq!(cfg.replacement_ceiling().as_secs(), 25 * 60);
        assert_eq!(cfg.poll_interval().as_secs(), 30);
        assert_eq!(cfg.alerts_per_poll(), 10);

        let set = GrafanaFeature {
            settle_mins: 7,
            replacement_ceiling_mins: 40,
            poll_secs: 5,
            fetch_count: 3,
            ..Default::default()
        };
        assert_eq!(set.settle_window().as_secs(), 7 * 60);
        assert_eq!(set.replacement_ceiling().as_secs(), 40 * 60);
        assert_eq!(set.poll_interval().as_secs(), 5);
        assert_eq!(set.alerts_per_poll(), 3);
    }

    #[test]
    fn two_names_on_the_grafana_list_are_reported_as_such() {
        let one = GrafanaFeature {
            allowed_users: vec!["a".into(), "".into()],
            ..Default::default()
        };
        assert!(!one.has_multiple_users());
        let two = GrafanaFeature {
            allowed_users: vec!["a".into(), "b".into()],
            ..Default::default()
        };
        assert!(two.has_multiple_users());
    }

    #[test]
    fn the_shipped_grafana_section_is_closed_and_carries_the_five_titles() {
        let features: Features =
            serde_json::from_str(include_str!("../assets/features.json")).expect("parses");
        assert!(!features.grafana.enabled, "ships disabled");
        assert!(features.grafana.allowed_users.is_empty(), "ships with nobody listed");
        assert!(!features.grafana_enabled_for("bconrad"));
        assert_eq!(features.grafana.settle_mins, 12);
        assert_eq!(features.grafana.replacement_ceiling_mins, 25);
        let titles = &features.grafana.title_contains;
        for want in [
            "Grafana-Missing-Filebeat-Info",
            "Grafana-Missing-Qualys-Info",
            "Grafana-Missing-Node-Exporter-Info",
            "Grafana-Missing-SplunkForwarder-Info",
            "Grafana-Missing-Crowdstrike-Info",
        ] {
            assert!(titles.iter().any(|t| t == want), "missing {want}");
        }
    }
}

#[cfg(test)]
mod node_exporter_fix_feature_tests {
    use super::*;

    #[test]
    fn node_exporter_fix_ships_closed() {
        let f: Features =
            serde_json::from_str(include_str!("../assets/features.json")).expect("parses");
        let c = &f.node_exporter_fix;
        assert!(!c.enabled);
        assert!(c.allowed_users.is_empty());
        assert_eq!(c.title_contains, vec!["Cassandra-Missing-Node-Exporter-Info"]);
        assert_eq!(c.refresh_applications, vec!["Grafana", "Prometheus", "UAA", "UserManager"]);
        assert!(c.allowed_environments.is_empty(), "ships handling no environment");
        assert_eq!(c.batch_size, 5);
        assert_eq!(c.settle_mins, 12);
        assert_eq!(c.occurrence_window_mins, 1440);
        assert_eq!(c.max_occurrences, 2);
        assert_eq!(c.refresh_max_occurrences, 1);
        assert_eq!(c.refresh_ceiling_mins, 45);
        assert_eq!(c.metrics_fresh_mins, 10);
        assert_eq!(c.node_exporter_version, "1.6.1");
        assert_eq!(c.poll_secs, 30);
        assert_eq!(c.fetch_count, 10);
        assert!(!f.node_exporter_fix_enabled_for("bconrad"));
    }

    #[test]
    fn the_windows_credential_list_ships_empty_and_names_users_only() {
        let f: Features =
            serde_json::from_str(include_str!("../assets/features.json")).expect("parses");
        assert!(f.node_exporter_fix.windows_credential_users.is_empty(), "ships []");
        assert!(!f.node_exporter_windows_credential_for("bconrad"));

        let mut f = Features::default();
        f.node_exporter_fix.windows_credential_users = vec!["*".to_string()];
        assert!(!f.node_exporter_windows_credential_for("bconrad"), "'*' is not honoured");
        f.node_exporter_fix.windows_credential_users = vec!["  ".to_string(), "".to_string()];
        assert!(!f.node_exporter_windows_credential_for(""), "a blank entry names nobody");
        assert!(!f.node_exporter_windows_credential_for("  "));
        f.node_exporter_fix.windows_credential_users = vec![" BConrad ".to_string()];
        assert!(f.node_exporter_windows_credential_for("bconrad"), "case-insensitive, trimmed");
        assert!(f.node_exporter_windows_credential_for(" BCONRAD"));
        assert!(!f.node_exporter_windows_credential_for(""), "an unknown OS user is on no list");
        assert!(!f.node_exporter_windows_credential_for("someone.else"));
        // Independent of the watcher's own gate.
        assert!(!f.node_exporter_fix.enabled);
    }

    #[test]
    fn node_exporter_fix_wildcard_is_not_honoured() {
        let c = NodeExporterFixFeature {
            enabled: true,
            allowed_users: vec!["*".to_string()],
            ..Default::default()
        };
        assert!(!c.is_allowed_user("bconrad"));
        assert!(!c.is_listed_user("bconrad"));
    }

    #[test]
    fn node_exporter_fix_gate_needs_both_keys() {
        let mut c = NodeExporterFixFeature {
            allowed_users: vec!["bconrad".to_string()],
            ..Default::default()
        };
        assert!(c.is_listed_user("bconrad"));
        assert!(!c.is_allowed_user("bconrad"));
        c.enabled = true;
        assert!(c.is_allowed_user("BCONRAD"));
        assert!(!c.is_allowed_user("other"));
        assert!(!c.is_allowed_user(""));
        let off = NodeExporterFixFeature { enabled: true, ..Default::default() };
        assert!(!off.is_allowed_user("bconrad"));
        let f = Features { node_exporter_fix: c, ..Default::default() };
        assert!(f.node_exporter_fix_enabled_for("bconrad"));
    }

    #[test]
    fn node_exporter_fix_defaults_when_section_missing() {
        let f: Features = serde_json::from_str("{}").expect("parses");
        let c = &f.node_exporter_fix;
        assert!(!c.enabled);
        assert!(c.allowed_users.is_empty());
        assert!(c.allowed_environments.is_empty(), "a missing list handles nothing");
        assert_eq!(c.batch_size, 5);
        assert!(!f.node_exporter_fix_enabled_for("bconrad"));
    }
}

#[cfg(test)]
mod disk_grow_feature_tests {
    use super::*;

    #[test]
    fn the_disk_grow_gate_needs_enabled_and_the_list_and_never_honours_a_wildcard() {
        let wild = DiskGrowFeature {
            enabled: true,
            allowed_users: vec!["*".to_string()],
            ..Default::default()
        };
        assert!(!wild.is_allowed_user("bconrad"), "'*' is not honoured");
        assert!(!wild.is_listed_user("bconrad"));

        let off = DiskGrowFeature {
            enabled: false,
            allowed_users: vec!["bconrad".to_string()],
            ..Default::default()
        };
        assert!(off.is_listed_user("bconrad"));
        assert!(!off.is_allowed_user("bconrad"), "listed but not enabled");

        let on = DiskGrowFeature {
            enabled: true,
            allowed_users: vec!["bconrad".to_string()],
            ..Default::default()
        };
        assert!(on.is_allowed_user("BCONRAD"));
        assert!(!on.is_allowed_user(""), "an unknown user is on no list");
        let f = Features {
            disk_grow: on,
            ..Default::default()
        };
        assert!(f.disk_grow_enabled_for("bconrad"));
        assert!(!f.disk_grow_enabled_for("other"));
    }

    #[test]
    fn no_grow_matches_title_words_case_insensitively_and_ignores_blanks() {
        let cfg = DiskGrowFeature {
            no_grow_title_words: vec![" Reaper ".into(), "".into(), "  ".into()],
            ..Default::default()
        };
        assert!(cfg.no_grow("[EC2]: dev1-REAPER-100-DiskUtilization-Warning"));
        assert!(!cfg.no_grow("[EC2]: dev1-Cassandra-100-DiskUtilization-Warning"));
        assert!(!DiskGrowFeature::default().no_grow("anything reaper"));
        assert_eq!(cfg.no_grow_wait().as_secs(), 12 * 60);
        assert_eq!(cfg.cooldown().as_secs(), 24 * 60 * 60);
        assert_eq!(load().disk_grow.cooldown().as_secs(), 24 * 60 * 60);
        assert!(ec2_manager_shipped_no_grow_includes_reaper());
    }

    fn ec2_manager_shipped_no_grow_includes_reaper() -> bool {
        load().disk_grow.no_grow("[EC2]: x-Reaper-DiskUtilization-Warning")
    }

    #[test]
    fn exclusions_match_case_insensitively_and_a_blank_entry_excludes_nothing() {
        let cfg = DiskGrowFeature {
            excluded_environments: vec![" dev1 ".into(), "".into()],
            ..Default::default()
        };
        assert!(cfg.excludes("DEV1"));
        assert!(cfg.excludes("dev1"));
        assert!(!cfg.excludes("PROD"));
        assert!(!cfg.excludes(""));
        assert!(cfg.names_any_exclusion());
        let blank = DiskGrowFeature {
            excluded_environments: vec!["".into(), " ".into()],
            ..Default::default()
        };
        assert!(!blank.names_any_exclusion());
        assert!(!blank.excludes(""));
    }

    #[test]
    fn every_disk_grow_window_falls_back_to_its_default_rather_than_zero() {
        let cfg = DiskGrowFeature::default();
        assert_eq!(cfg.poll_interval().as_secs(), 30);
        assert_eq!(cfg.alerts_per_poll(), 10);
        assert_eq!(cfg.usable_wait().as_secs(), 15 * 60);
        assert_eq!(cfg.optimize_ceiling().as_secs(), 12 * 3600);
        let set = DiskGrowFeature {
            poll_secs: 5,
            fetch_count: 3,
            usable_wait_mins: 2,
            optimize_ceiling_mins: 90,
            ..Default::default()
        };
        assert_eq!(set.poll_interval().as_secs(), 5);
        assert_eq!(set.alerts_per_poll(), 3);
        assert_eq!(set.usable_wait().as_secs(), 120);
        assert_eq!(set.optimize_ceiling().as_secs(), 90 * 60);
    }

    #[test]
    fn two_names_on_the_disk_grow_list_are_reported_as_such() {
        let one = DiskGrowFeature {
            allowed_users: vec!["a".into(), "".into()],
            ..Default::default()
        };
        assert!(!one.has_multiple_users());
        let two = DiskGrowFeature {
            allowed_users: vec!["a".into(), "b".into()],
            ..Default::default()
        };
        assert!(two.has_multiple_users());
    }

    #[test]
    fn the_shipped_disk_grow_section_is_closed() {
        let features: Features =
            serde_json::from_str(include_str!("../assets/features.json")).expect("parses");
        assert!(!features.disk_grow.enabled);
        assert!(features.disk_grow.allowed_users.is_empty());
        assert!(features.disk_grow.excluded_environments.is_empty());
        assert!(!features.disk_grow_enabled_for("bconrad"));
        assert_eq!(features.disk_grow.optimize_ceiling_mins, 720);
    }
}
