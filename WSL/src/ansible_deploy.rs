//! Scripts -> On-Call -> Fix Missing Agent Info: deploying node exporter.
//!
//! Node exporter is rolled out by an Ansible playbook in the CatalystDevOps
//! repo (`ansible/deploy_node_exporter.yaml`), run from a bastion by a person
//! logged in as themselves. This module is the pure half: the lines typed
//! into the bastion's terminal, and reading the result back off the screen.
//! The GUI opens the tab and polls it.
//!
//! Things that are easy to get wrong, and are decided here:
//!
//! * **The playbook takes `-e host=<ApplicationName>`.** Its `hosts:` is
//!   `"{{ host }}"`, and the dynamic inventories key a group on the
//!   `ApplicationName` tag with no prefix, so the group *is* the tag value.
//!   `--limit` then narrows that group to specific hosts.
//! * **The inventory depends on the environment.** Each file under
//!   `inventories/` filters on `tag:mmodal_env`, so the file is found on the
//!   bastion by that value, and refused unless exactly one file matches.
//! * **The vault password never appears in a command line or the history.**
//!   It is exported base64-encoded under `HISTCONTROL=ignorespace` and the
//!   screen is cleared, the same hygiene the Vault IAM dialog uses, and it is
//!   handed to ansible through a process substitution, never a file.
//! * **The verdict comes from markers assembled at run time.** The shell
//!   echoes the command line before running it, so a literal marker in the
//!   command would be read as the result. Anything unconfirmed is a failure.

use base64::Engine;
use std::time::Duration;

/// The playbook that installs node exporter and its collectors.
pub const NODE_EXPORTER_PLAYBOOK: &str = "deploy_node_exporter.yaml";

/// The playbook that installs filebeat. Its `hosts:` is
/// `{{ host | default('<every application group>') }}`, so like node exporter
/// it is aimed with `-e host=<group>`. (Older checkouts had the fixed list
/// only, which is one reason every run pulls the playbooks first.)
pub const FILEBEAT_PLAYBOOK: &str = "deploy_filebeat_no_tls.yaml";

/// The login on the **target** instances (`ansible-playbook -u`), as in the
/// repo's runbooks. Not the person's login on the bastion.
pub const TARGET_SSH_USER: &str = "ec2-user";

/// Printed (by the shell, from `${m}`) when the run starts.
pub const START_MARKER_PREFIX: &str = "__ANSIBLE_DEPLOY_START_";
/// Printed when the run ends, followed by `<nonce>_RC=<exit code>`.
pub const DONE_MARKER_PREFIX: &str = "__ANSIBLE_DEPLOY_DONE_";

const PASSWORD_VAR: &str = "ANSIBLE_DEPLOY_VP";

/// What the target box names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    InstanceId,
    ApplicationName,
}

impl TargetKind {
    pub fn label(self) -> &'static str {
        match self {
            TargetKind::InstanceId => "Instance ID",
            TargetKind::ApplicationName => "ApplicationName",
        }
    }
}

/// Everything one deploy needs. Every field that reaches the shell is
/// whitelisted by [`DeployRequest::validate`], not escaped.
#[derive(Clone, Debug)]
pub struct DeployRequest {
    pub playbook: String,
    /// Bastion login: `sudo su - <this>`.
    pub login_user: String,
    /// The `ansible` directory of the CatalystDevOps checkout, on the bastion.
    /// Absolute, or beginning `$HOME/`.
    pub ansible_dir: String,
    /// `MMODAL_ENV`, used to find the dynamic inventory.
    pub env: String,
    /// Optional inventory path relative to `ansible_dir`; replaces the lookup.
    pub inventory: String,
    /// Private key for the targets, on the bastion.
    pub key_path: String,
    pub vault_password: String,
    /// `ApplicationName` groups for `-e host=`.
    pub groups: Vec<String>,
    /// Inventory hostnames for `--limit`; empty runs the whole group.
    pub limit: Vec<String>,
    /// `--check --diff`: report what would change, change nothing.
    pub check: bool,
    /// Switch the checkout to `master` before pulling. Off: pull whatever
    /// branch the checkout is on.
    pub switch_to_master: bool,
}

fn plain(s: &str, extra: &[char]) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.' || extra.contains(&c))
}

/// The `ansible` directory of the checkout: always under `$HOME`, which is
/// the logged-in user's own home once `sudo su - <user>` has run, so it is
/// `/efs/home/<first.last>/...` for a person and `/home/ec2-user/...` for
/// `ec2-user` without the app having to know either path.
pub fn default_ansible_dir() -> String {
    "$HOME/CatalystDevOps/ansible".to_string()
}

/// The key for a bastion: the bastion's name without `-bastion`, as
/// `$HOME/.ssh/<name>.pem`. `nv-ucd-ci-catalyst-bastion` ->
/// `$HOME/.ssh/nv-ucd-ci-catalyst.pem`. A deploy server shares its
/// environment's key, so `nv-ucd-ci-DeployServer` -> `nv-ucd-ci-catalyst.pem`.
/// Empty when the bastion has no usable name.
pub fn default_key_path(bastion_name: &str) -> String {
    let name = bastion_name.trim();
    let lower = name.to_ascii_lowercase();
    let stem = if lower.ends_with("-deployserver") {
        format!("{}-catalyst", &name[..name.len() - "-deployserver".len()])
    } else {
        name.strip_suffix("-bastion").unwrap_or(name).to_string()
    };
    let stem = stem.as_str();
    if !plain(stem, &[]) {
        return String::new();
    }
    format!("$HOME/.ssh/{stem}.pem")
}

/// A path as the shell should see it: single-quoted when absolute, and
/// double-quoted so `$HOME` still expands when it begins with that.
fn shell_path(p: &str) -> Result<String, String> {
    let p = p.trim();
    let body_ok = |b: &str| plain(b, &['/']) && !b.contains("..");
    if let Some(rest) = p.strip_prefix("$HOME/") {
        if body_ok(rest) {
            return Ok(format!("\"$HOME/{rest}\""));
        }
    } else if let Some(rest) = p.strip_prefix("~/") {
        if body_ok(rest) {
            return Ok(format!("\"$HOME/{rest}\""));
        }
    } else if p.starts_with('/') && body_ok(&p[1..]) {
        return Ok(format!("'{p}'"));
    }
    Err(format!("{p:?} is not a plain absolute path (letters, digits and / . _ - only)"))
}

impl DeployRequest {
    pub fn validate(&self) -> Result<(), String> {
        let pb = &self.playbook;
        if !(plain(pb, &[]) && (pb.ends_with(".yaml") || pb.ends_with(".yml"))) {
            return Err(format!("playbook {pb:?} is not a plain .yaml file name"));
        }
        if !plain(self.login_user.trim(), &[]) {
            return Err("the bastion username is empty or has characters other than letters, digits . _ -".to_string());
        }
        shell_path(&self.ansible_dir).map_err(|e| format!("ansible directory: {e}"))?;
        shell_path(&self.key_path).map_err(|e| format!("ssh key: {e}"))?;
        let inv = self.inventory.trim();
        if inv.is_empty() {
            if !plain(self.env.trim(), &[]) {
                return Err("the environment is needed to find the inventory (or give an inventory path)".to_string());
            }
        } else if inv.starts_with('/') || inv.contains("..") || !plain(inv, &['/']) {
            return Err("the inventory must be a plain path relative to the ansible directory".to_string());
        }
        if self.vault_password.is_empty() {
            return Err("the ansible vault password is empty".to_string());
        }
        if self.groups.is_empty() {
            return Err("no ApplicationName to deploy to".to_string());
        }
        if let Some(bad) = self.groups.iter().find(|g| !plain(g, &[])) {
            return Err(format!("{bad:?} is not a usable ApplicationName"));
        }
        if let Some(bad) = self.limit.iter().find(|h| !plain(h, &[])) {
            return Err(format!("{bad:?} is not a usable inventory hostname"));
        }
        Ok(())
    }
}

/// The lines typed into the bastion tab, in order. The caller inserts its
/// terminal-prep sentinel after the first line (the `sudo su -`), as every
/// other Scripts run does.
pub fn steps(req: &DeployRequest, nonce: &str) -> Result<Vec<String>, String> {
    steps_many(&[(req.clone(), nonce.to_string())])
}

/// One login and several playbook runs in it, in order. The login, password,
/// directory and key are the first request's: the runs share a session, so
/// every request must agree on them. The password is only dropped from the
/// environment after the last run.
pub fn steps_many(runs: &[(DeployRequest, String)]) -> Result<Vec<String>, String> {
    let Some((first, _)) = runs.first() else {
        return Err("nothing to run".to_string());
    };
    for (req, nonce) in runs {
        req.validate()?;
        if !plain(nonce, &[]) || nonce.contains(['-', '.', '_']) {
            return Err("the run id must be letters and digits only".to_string());
        }
        if req.login_user.trim() != first.login_user.trim()
            || req.vault_password != first.vault_password
            || req.ansible_dir.trim() != first.ansible_dir.trim()
            || req.key_path.trim() != first.key_path.trim()
        {
            return Err("runs in one session must share the login, password, directory and key".to_string());
        }
    }
    let password_b64 = base64::engine::general_purpose::STANDARD.encode(first.vault_password.as_bytes());
    let mut out = vec![
        format!("sudo su - {}", first.login_user.trim()),
        "export HISTCONTROL=ignorespace".to_string(),
        // Leading space: kept out of the history by HISTCONTROL above.
        format!(" export {PASSWORD_VAR}='{password_b64}'; clear"),
    ];
    for (i, (req, nonce)) in runs.iter().enumerate() {
        out.push(run_line(req, nonce, i + 1 == runs.len())?);
    }
    Ok(out)
}

/// The one-line run for one playbook. `last` also drops the password from
/// the environment.
fn run_line(req: &DeployRequest, nonce: &str, last: bool) -> Result<String, String> {
    let dir = shell_path(&req.ansible_dir)?;
    let key = shell_path(&req.key_path)?;
    let inv = req.inventory.trim();
    let inventory_part = if inv.is_empty() {
        let env = req.env.trim();
        format!(
            "INV=$(grep -rliE '^[[:space:]]*tag:mmodal_env:[[:space:]]*{env}[[:space:]]*$' inventories \
             --include='*dynamic_inventory*.aws_ec2.yaml'); ALL=\"$INV\"; \
             [ \"$(printf '%s\\n' \"$INV\" | grep -c .)\" = 1 ] || \
             INV=$(printf '%s\\n' \"$INV\" | grep -v -- '-old/'); \
             [ \"$(printf '%s\\n' \"$INV\" | grep -c .)\" = 1 ] || \
             {{ echo \"inventory lookup for {env}: expected exactly one match, got: $ALL\"; false; }}"
        )
    } else {
        format!(
            "INV='{inv}'; [ -f \"$INV\" ] || {{ echo \"inventory not found: $INV\"; false; }}"
        )
    };
    let git = git_update(req.switch_to_master);
    let mut cmd = format!(
        "ansible-playbook {} -i \"$INV\" -u {TARGET_SSH_USER} \
         --private-key={key}",
        req.playbook,
    );
    cmd.push_str(&format!(" -e host={}", req.groups.join(",")));
    // Node exporter and filebeat take their hosts from `-e host=` alone.
    // Any other playbook might have a fixed host list, where no limit would
    // mean every host in it, so those are always limited: the named hosts,
    // or failing that the groups.
    let limit: &Vec<String> = if req.limit.is_empty() && req.playbook != NODE_EXPORTER_PLAYBOOK && req.playbook != FILEBEAT_PLAYBOOK {
        &req.groups
    } else {
        &req.limit
    };
    if !limit.is_empty() {
        cmd.push_str(&format!(" --limit \"{}\"", limit.join(",")));
    }
    if req.check {
        cmd.push_str(" --check --diff");
    }
    cmd.push_str(&format!(
        " --vault-password-file <(echo \"${PASSWORD_VAR}\" | base64 -d)"
    ));

    let cleanup = if last { format!("unset {PASSWORD_VAR} INV ALL") } else { "unset INV ALL".to_string() };
    // The whole run is ONE line: anything typed while ansible is running goes
    // to whatever is reading the terminal, which could be a host-key prompt.
    Ok(format!(
        "m=START; echo \"{START_MARKER_PREFIX_TEMPLATE}{nonce}\"; \
         cd {dir} && {git} && {{ {inventory_part}; }} && {cmd}; rc=$?; {cleanup}; \
         m=DONE; echo \"{DONE_MARKER_TEMPLATE}{nonce}_RC=${{rc}}\"",
        START_MARKER_PREFIX_TEMPLATE = "__ANSIBLE_DEPLOY_${m}_",
        DONE_MARKER_TEMPLATE = "__ANSIBLE_DEPLOY_${m}_",
    ))
}

/// Every run starts from a fresh checkout of the playbooks: a fast-forward
/// pull only, so local edits are never discarded and a checkout that cannot
/// be brought up to date stops the run instead of deploying stale playbooks.
/// With `switch_to_master` the checkout is first moved to `master`, which git
/// refuses if local changes would be overwritten; the changes are then
/// stashed (recoverable with `git stash pop`) and the switch retried, and only
/// a second failure stops the run.
fn git_update(switch_to_master: bool) -> String {
    let switch = if switch_to_master {
        "{ git checkout master || { echo \"git checkout master failed: stashing local changes and retrying (git stash pop restores them)\"; \
         git stash && git checkout master; } || { echo \"git checkout master failed even after a stash: not running playbooks from another branch\"; false; }; } && "
    } else {
        ""
    };
    format!(
        "{switch}{{ git pull --ff-only || {{ echo \"git pull failed: not running playbooks from a stale checkout\"; false; }}; }}"
    )
}

/// The base64 form of the password, for redacting it from anything logged.
pub fn password_b64(password: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(password.as_bytes())
}

/// Replace every secret in `text`. Empty secrets are skipped, since replacing
/// an empty string would mangle the whole text.
pub fn redact(text: &str, secrets: &[&str]) -> String {
    let mut out = text.to_string();
    for s in secrets.iter().filter(|s| !s.is_empty()) {
        out = out.replace(s, "<redacted>");
    }
    out
}

/// The terminal text after the last START marker and before its DONE marker
/// (when the run has ended): this run's output and nothing else, even when
/// several runs share a terminal. `None` when the run never started.
pub fn output_after_start<'a>(text: &'a str, nonce: &str) -> Option<&'a str> {
    let marker = format!("{START_MARKER_PREFIX}{nonce}");
    let done = format!("{DONE_MARKER_PREFIX}{nonce}_RC=");
    let mut found: Option<usize> = None;
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        if line.trim() == marker {
            found = Some(offset + line.len());
        }
        offset += line.len();
    }
    let rest = &text[found?..];
    let mut end = rest.len();
    let mut at = 0usize;
    for line in rest.split_inclusive('\n') {
        if line.trim().starts_with(done.as_str()) {
            end = at;
            break;
        }
        at += line.len();
    }
    Some(&rest[..end])
}

// ---- Catching a run that has stopped making progress ----------------------
//
// A run ends on its DONE marker, but if the terminal is disturbed before the
// playbook starts (a prep overlapping the typed commands) neither marker ever
// prints, and without these rules the row would tick for the whole hour cap.

/// How long after the worker has typed everything the START marker may take.
/// It is printed by the first thing the run line does, so this is generous.
pub const START_GRACE: Duration = Duration::from_secs(45);
/// Backstop when the worker never reports it has finished typing: its own
/// waits are bounded (login 45s, prep 30s, a few steps), so this is far past
/// any healthy setup.
pub const SETUP_CAP: Duration = Duration::from_secs(5 * 60);
/// A started playbook that has printed nothing for this long. Ansible prints a
/// header per task, so a quarter of an hour of silence is not a slow task.
pub const SILENCE_CAP: Duration = Duration::from_secs(15 * 60);

/// What the poller knows about the first job that has not finished.
pub struct JobProgress {
    /// Its START marker has been seen at least once. Sticky: the terminal
    /// keeps 2,500 lines, so a long run's marker scrolls out, and "not on
    /// screen now" must never be read as "never started".
    pub started: bool,
    /// Time since everything it needs was typed and (for a later job) the job
    /// before it ended. `None` while the worker is still sending.
    pub since_ready: Option<Duration>,
    pub since_run_start: Duration,
    /// Time since the terminal's text last changed.
    pub since_output: Duration,
}

pub enum Stuck {
    NeverStarted(String),
    Silent(String),
}

impl Stuck {
    pub fn message(&self) -> &str {
        match self {
            Stuck::NeverStarted(m) | Stuck::Silent(m) => m,
        }
    }
}

pub fn stuck_reason(p: &JobProgress) -> Option<Stuck> {
    if !p.started {
        if p.since_ready.is_some_and(|d| d >= START_GRACE) {
            return Some(Stuck::NeverStarted(format!(
                "the playbook never started: {}s after the login steps were sent there is no sign of it, \
                 so the terminal was probably disturbed after login (typed commands did not run); \
                 check the bastion tab",
                START_GRACE.as_secs()
            )));
        }
        if p.since_run_start >= SETUP_CAP {
            return Some(Stuck::NeverStarted(format!(
                "no sign of the playbook starting after {} minutes; check the bastion tab",
                SETUP_CAP.as_secs() / 60
            )));
        }
        return None;
    }
    if p.since_output >= SILENCE_CAP {
        return Some(Stuck::Silent(format!(
            "no output for {} minutes; the run may be hung, check the bastion tab",
            SILENCE_CAP.as_secs() / 60
        )));
    }
    None
}

/// Typed into the bastion when a run is given up on before it started:
/// Ctrl+C flushes whatever is still queued as input, so a deploy that never
/// started cannot fire later when the shell frees up, and the vault password
/// is dropped from the shell's environment. (Never sent for a started run: it
/// would kill a playbook that is genuinely working.)
pub fn cancel_unstarted_bytes() -> Vec<u8> {
    format!("\u{3} unset {PASSWORD_VAR}\r").into_bytes()
}

/// The exit code printed by the DONE marker, if the run has ended.
pub fn done_rc(text: &str, nonce: &str) -> Option<i32> {
    let prefix = format!("{DONE_MARKER_PREFIX}{nonce}_RC=");
    text.lines()
        .rev()
        .find_map(|l| l.trim().strip_prefix(prefix.as_str()))
        .and_then(|rc| rc.trim().parse().ok())
}

/// One host's line from `PLAY RECAP`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecapRow {
    pub host: String,
    pub ok: u32,
    pub changed: u32,
    pub unreachable: u32,
    pub failed: u32,
}

impl RecapRow {
    pub fn describe(&self) -> String {
        format!(
            "{}: ok={} changed={} unreachable={} failed={}",
            self.host, self.ok, self.changed, self.unreachable, self.failed
        )
    }

    pub fn is_clean(&self) -> bool {
        self.unreachable == 0 && self.failed == 0
    }
}

/// The hosts listed after the last `PLAY RECAP`.
pub fn parse_play_recap(text: &str) -> Vec<RecapRow> {
    let lines: Vec<&str> = text.lines().collect();
    let Some(start) = lines.iter().rposition(|l| l.trim_start().starts_with("PLAY RECAP")) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for line in &lines[start + 1..] {
        let line = line.trim();
        if line.is_empty() {
            if rows.is_empty() {
                continue;
            }
            break;
        }
        let Some((host, rest)) = line.split_once(" : ") else {
            break;
        };
        let get = |key: &str| -> Option<u32> {
            rest.split_whitespace()
                .find_map(|t| t.strip_prefix(key))
                .and_then(|v| v.strip_prefix('='))
                .and_then(|v| v.parse().ok())
        };
        let (Some(ok), Some(failed)) = (get("ok"), get("failed")) else {
            break;
        };
        rows.push(RecapRow {
            host: host.trim().to_string(),
            ok,
            changed: get("changed").unwrap_or(0),
            unreachable: get("unreachable").unwrap_or(0),
            failed,
        });
    }
    rows
}

/// How a deploy ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeployVerdict {
    Succeeded { hosts: usize, changed: u32 },
    Failed(String),
    /// Nothing says the run finished. Treated as a failure by every caller.
    Unconfirmed(String),
}

impl DeployVerdict {
    pub fn is_success(&self) -> bool {
        matches!(self, DeployVerdict::Succeeded { .. })
    }
}

/// Read a finished (or unfinished) run off the terminal text.
pub fn deploy_verdict(text: &str, nonce: &str) -> DeployVerdict {
    let Some(rc) = done_rc(text, nonce) else {
        return DeployVerdict::Unconfirmed(
            "no result marker on the terminal: the run may still be going, or the session ended".to_string(),
        );
    };
    let mine = output_after_start(text, nonce).unwrap_or(text);
    let rows = parse_play_recap(mine);
    let unclean: Vec<String> = rows.iter().filter(|r| !r.is_clean()).map(RecapRow::describe).collect();
    if rc != 0 {
        let detail = if unclean.is_empty() {
            "see the terminal tab".to_string()
        } else {
            unclean.join("; ")
        };
        return DeployVerdict::Failed(format!("ansible-playbook exited {rc} ({detail})"));
    }
    if rows.is_empty() && mine.to_ascii_lowercase().contains("no hosts matched") {
        return DeployVerdict::Failed(
            "no hosts matched: the playbook's own host list and --limit share no host, so \
             nothing ran"
                .to_string(),
        );
    }
    if rows.is_empty() {
        return DeployVerdict::Unconfirmed(
            "ansible-playbook exited 0 but printed no PLAY RECAP".to_string(),
        );
    }
    if !unclean.is_empty() {
        return DeployVerdict::Failed(unclean.join("; "));
    }
    DeployVerdict::Succeeded {
        hosts: rows.len(),
        changed: rows.iter().map(|r| r.changed).sum(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every run pulls the playbooks first, before the inventory lookup, and
    /// a pull that cannot fast-forward stops the run.
    #[test]
    fn every_run_pulls_the_playbooks_first_and_stops_if_it_cannot() {
        let line = run_line(&req(), "abc", true).unwrap();
        let cd = line.find("cd ").unwrap();
        let pull = line.find("git pull --ff-only").expect("a pull");
        let play = line.find("ansible-playbook").unwrap();
        assert!(cd < pull && pull < play);
        assert!(line.contains("git pull --ff-only || {"));
        assert!(line.contains("git checkout master"), "switch is on in req()");
        let pull_pos = line.find("git pull --ff-only").unwrap();
        assert!(line.find("git checkout master").unwrap() < pull_pos, "switch before pull");
        assert!(line.contains("git stash && git checkout master"), "a failed switch stashes and retries");
        let mut stay = req();
        stay.switch_to_master = false;
        let line = run_line(&stay, "abc", true).unwrap();
        assert!(!line.contains("git checkout") && !line.contains("git stash"), "unticked stays on the current branch");
        assert!(line.contains("git pull --ff-only"));
        assert!(line.contains("&& { INV="), "the lookup still follows the pull");
    }

    #[test]
    fn a_run_where_no_hosts_matched_is_a_failure_that_says_so() {
        let text = "__ANSIBLE_DEPLOY_START_n1\nPLAY [x] ***\nskipping: no hosts matched\n\nPLAY RECAP ***\n\n__ANSIBLE_DEPLOY_DONE_n1_RC=0\n";
        match deploy_verdict(text, "n1") {
            DeployVerdict::Failed(why) => assert!(why.contains("no hosts matched"), "{why}"),
            other => panic!("{other:?}"),
        }
    }

    fn req() -> DeployRequest {
        DeployRequest {
            playbook: NODE_EXPORTER_PLAYBOOK.to_string(),
            login_user: "first.last".to_string(),
            ansible_dir: "/efs/home/first.last/CatalystDevOps/ansible".to_string(),
            env: "ci".to_string(),
            inventory: String::new(),
            key_path: "/efs/home/first.last/.ssh/nv-ucd-ci-catalyst.pem".to_string(),
            vault_password: "p@ss'w\"ord $x".to_string(),
            groups: vec!["cassandra".to_string()],
            limit: vec!["ip-10-255-211-39.ec2.internal".to_string(), "ip-10-255-214-88.ec2.internal".to_string()],
            check: true,
            switch_to_master: true,
        }
    }

    fn recap(rows: &str) -> String {
        format!(
            "{START_MARKER_PREFIX}abc\nTASK [x]\nPLAY RECAP *********************\n{rows}\n\nPlaybook run took 0 days\n\
             {DONE_MARKER_PREFIX}abc_RC=0\n"
        )
    }

    #[test]
    fn the_steps_log_in_hide_the_password_and_run_one_line() {
        let s = steps(&req(), "abc").unwrap();
        assert_eq!(s.len(), 4);
        assert_eq!(s[0], "sudo su - first.last");
        assert_eq!(s[1], "export HISTCONTROL=ignorespace");
        assert!(s[2].starts_with(' '), "a leading space keeps it out of the history");
        assert!(s[2].ends_with("; clear"));
        for line in &s {
            assert!(!line.contains("p@ss"), "the password is never typed in the clear: {line}");
            assert!(!line.contains('\n'), "each step is one line");
        }
        assert!(s[2].contains(&password_b64("p@ss'w\"ord $x")));
        // The run line never carries the encoded password, only the variable.
        assert!(!s[3].contains(&password_b64("p@ss'w\"ord $x")));
    }

    #[test]
    fn the_run_line_is_the_command_the_runbook_uses() {
        let run = &steps(&req(), "abc").unwrap()[3];
        assert!(run.contains("cd '/efs/home/first.last/CatalystDevOps/ansible' &&"));
        assert!(run.contains("ansible-playbook deploy_node_exporter.yaml -i \"$INV\" -u ec2-user"));
        assert!(run.contains("--private-key='/efs/home/first.last/.ssh/nv-ucd-ci-catalyst.pem'"));
        assert!(run.contains("-e host=cassandra"));
        assert!(run.contains("--limit \"ip-10-255-211-39.ec2.internal,ip-10-255-214-88.ec2.internal\""));
        assert!(run.contains("--check --diff"));
        assert!(run.contains("--vault-password-file <(echo \"$ANSIBLE_DEPLOY_VP\" | base64 -d)"));
        assert!(run.contains("tag:mmodal_env:[[:space:]]*ci[[:space:]]*$"));
        assert!(run.contains("unset ANSIBLE_DEPLOY_VP INV ALL"));
    }

    #[test]
    fn a_real_run_drops_check_and_an_application_run_has_no_limit() {
        let mut r = req();
        r.check = false;
        r.limit.clear();
        let run = &steps(&r, "abc").unwrap()[3];
        assert!(!run.contains("--check"));
        assert!(!run.contains("--limit"));
    }

    #[test]
    fn the_markers_are_assembled_at_run_time() {
        let run = &steps(&req(), "abc").unwrap()[3];
        // The echoed command must not contain either marker verbatim, or the
        // shell's echo of it would read as the result.
        assert!(!run.contains(&format!("{START_MARKER_PREFIX}abc")));
        assert!(!run.contains(DONE_MARKER_PREFIX));
        assert!(run.contains("m=START;") && run.contains("m=DONE;"));
        assert!(run.contains("__ANSIBLE_DEPLOY_${m}_abc"));
    }

    #[test]
    fn an_inventory_override_replaces_the_lookup() {
        let mut r = req();
        r.inventory = "inventories/aws-catalyst-uae/aect/catalyst_aect_dynamic_inventory.aws_ec2.yaml".to_string();
        let run = &steps(&r, "abc").unwrap()[3];
        assert!(run.contains("INV='inventories/aws-catalyst-uae/aect/"));
        assert!(!run.contains("grep -rliE"));
    }

    #[test]
    fn home_relative_paths_still_expand() {
        let mut r = req();
        r.login_user = "ec2-user".to_string();
        r.ansible_dir = default_ansible_dir();
        r.key_path = default_key_path("nv-ucd-ci-catalyst-bastion");
        let run = &steps(&r, "abc").unwrap()[3];
        assert!(run.contains("cd \"$HOME/CatalystDevOps/ansible\" &&"));
        assert!(run.contains("--private-key=\"$HOME/.ssh/nv-ucd-ci-catalyst.pem\""));
    }

    #[test]
    fn defaults_use_home_and_follow_the_bastion_name() {
        // $HOME is the logged-in user's own home after `sudo su - <user>`, so
        // a person and ec2-user need no different path.
        assert_eq!(default_ansible_dir(), "$HOME/CatalystDevOps/ansible");
        assert_eq!(
            default_key_path("nv-ucd-ci-catalyst-bastion"),
            "$HOME/.ssh/nv-ucd-ci-catalyst.pem"
        );
        assert_eq!(default_key_path(""), "");
        assert_eq!(
            default_key_path("nv-ucd-gi-DeployServer"),
            "$HOME/.ssh/nv-ucd-gi-catalyst.pem",
            "a deploy server uses its environment's catalyst key"
        );
        assert_eq!(default_key_path("nv-ucd-gi-deployserver"), "$HOME/.ssh/nv-ucd-gi-catalyst.pem");
        assert_eq!(default_key_path("has space-bastion"), "");
    }

    #[test]
    fn anything_that_could_break_out_of_the_command_is_refused() {
        for (label, edit) in [
            ("user", Box::new(|r: &mut DeployRequest| r.login_user = "a;rm -rf /".into()) as Box<dyn Fn(&mut DeployRequest)>),
            ("dir", Box::new(|r: &mut DeployRequest| r.ansible_dir = "/x/$(id)".into())),
            ("dir dotdot", Box::new(|r: &mut DeployRequest| r.ansible_dir = "/x/../etc".into())),
            ("relative dir", Box::new(|r: &mut DeployRequest| r.ansible_dir = "ansible".into())),
            ("key", Box::new(|r: &mut DeployRequest| r.key_path = "/k' ; id #".into())),
            ("env", Box::new(|r: &mut DeployRequest| r.env = "ci'; id".into())),
            ("group", Box::new(|r: &mut DeployRequest| r.groups = vec!["a b".into()])),
            ("no group", Box::new(|r: &mut DeployRequest| r.groups.clear())),
            ("host", Box::new(|r: &mut DeployRequest| r.limit = vec!["h\";id;\"".into()])),
            ("playbook", Box::new(|r: &mut DeployRequest| r.playbook = "x.yaml; id".into())),
            ("inventory abs", Box::new(|r: &mut DeployRequest| r.inventory = "/etc/passwd".into())),
            ("password", Box::new(|r: &mut DeployRequest| r.vault_password.clear())),
        ] {
            let mut r = req();
            edit(&mut r);
            assert!(r.validate().is_err(), "{label} must be refused");
            assert!(steps(&r, "abc").is_err(), "{label}");
        }
        assert!(steps(&req(), "ab-c").is_err(), "a run id with punctuation is refused");
    }

    #[test]
    fn any_other_playbook_is_always_limited_and_still_gets_the_host_variable() {
        let mut r = req();
        r.playbook = "deploy_something_else.yaml".to_string();
        r.limit.clear();
        let run = &steps(&r, "abc").unwrap()[3];
        assert!(run.contains("ansible-playbook deploy_something_else.yaml"));
        assert!(run.contains("-e host=cassandra"), "harmless where unused, aims it where used");
        assert!(run.contains("--limit \"cassandra\""), "a fixed host list can never run unlimited: {run}");
        r.limit = vec!["ip-10-1-1-1.ec2.internal".to_string()];
        let run = &steps(&r, "abc").unwrap()[3];
        assert!(run.contains("--limit \"ip-10-1-1-1.ec2.internal\""));
        // Node exporter with no limit is still the whole group.
        let mut n = req();
        n.limit.clear();
        assert!(!steps(&n, "abc").unwrap()[3].contains("--limit"));
    }

    #[test]
    fn filebeat_is_aimed_by_its_host_variable_like_node_exporter() {
        let mut r = req();
        r.playbook = FILEBEAT_PLAYBOOK.to_string();
        r.limit.clear();
        let run = &steps(&r, "abc").unwrap()[3];
        assert!(run.contains("ansible-playbook deploy_filebeat_no_tls.yaml"));
        assert!(run.contains("-e host=cassandra"), "{run}");
        assert!(!run.contains("--limit"), "a whole running group needs no limit");
        r.limit = vec!["ip-10-255-211-39.ec2.internal".to_string()];
        let run = &steps(&r, "abc").unwrap()[3];
        assert!(run.contains("-e host=cassandra") && run.contains("--limit \"ip-10-255-211-39.ec2.internal\""));
    }

    #[test]
    fn several_runs_share_one_login_and_the_password_outlives_all_but_the_last() {
        let a = req();
        let mut b = req();
        b.playbook = FILEBEAT_PLAYBOOK.to_string();
        let s = steps_many(&[(a.clone(), "one".to_string()), (b.clone(), "two".to_string())]).unwrap();
        assert_eq!(s.len(), 5, "login, history, password, then a line per playbook");
        assert!(s[3].contains("deploy_node_exporter.yaml") && s[3].contains("__ANSIBLE_DEPLOY_${m}_one"));
        assert!(s[4].contains("deploy_filebeat_no_tls.yaml") && s[4].contains("__ANSIBLE_DEPLOY_${m}_two"));
        assert!(!s[3].contains("unset ANSIBLE_DEPLOY_VP"), "the second run still needs it");
        assert!(s[3].contains("unset INV ALL;") && s[4].contains("unset ANSIBLE_DEPLOY_VP INV ALL"));
        // Runs that disagree about who is logged in cannot share a session.
        b.login_user = "someone.else".to_string();
        assert!(steps_many(&[(a.clone(), "one".to_string()), (b, "two".to_string())]).is_err());
        b = a.clone();
        b.vault_password = "different".to_string();
        assert!(steps_many(&[(a, "one".to_string()), (b, "two".to_string())]).is_err());
        assert!(steps_many(&[]).is_err());
    }

    #[test]
    fn one_runs_output_stops_at_its_own_done_marker() {
        let t = format!(
            "{START_MARKER_PREFIX}one\nfirst\nPLAY RECAP\nh : ok=1 changed=0 unreachable=0 failed=0\n\
             {DONE_MARKER_PREFIX}one_RC=0\n{START_MARKER_PREFIX}two\nsecond\n"
        );
        let one = output_after_start(&t, "one").unwrap();
        assert!(one.contains("first") && !one.contains("second") && !one.contains("_RC="));
        assert_eq!(output_after_start(&t, "two"), Some("second\n"));
        assert_eq!(deploy_verdict(&t, "one"), DeployVerdict::Succeeded { hosts: 1, changed: 0 });
        assert!(matches!(deploy_verdict(&t, "two"), DeployVerdict::Unconfirmed(_)));
    }

    #[test]
    fn a_clean_recap_succeeds() {
        let t = recap("ip-10-0-0-1.ec2.internal : ok=12 changed=3 unreachable=0 failed=0 skipped=2 rescued=0 ignored=0\n\
                       ip-10-0-0-2.ec2.internal : ok=12 changed=0 unreachable=0 failed=0 skipped=2 rescued=0 ignored=0");
        let rows = parse_play_recap(&t);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].host, "ip-10-0-0-1.ec2.internal");
        assert_eq!(deploy_verdict(&t, "abc"), DeployVerdict::Succeeded { hosts: 2, changed: 3 });
    }

    #[test]
    fn a_failed_or_unreachable_host_fails_the_run() {
        let t = recap("a.ec2.internal : ok=1 changed=0 unreachable=1 failed=0 skipped=0 rescued=0 ignored=0");
        assert!(matches!(deploy_verdict(&t, "abc"), DeployVerdict::Failed(_)), "exit 0 with an unreachable host");
        let t = recap("a.ec2.internal : ok=1 changed=0 unreachable=0 failed=1 skipped=0 rescued=0 ignored=0")
            .replace("_RC=0", "_RC=2");
        match deploy_verdict(&t, "abc") {
            DeployVerdict::Failed(why) => assert!(why.contains("exited 2") && why.contains("failed=1"), "{why}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_missing_marker_or_recap_is_never_success() {
        assert!(matches!(deploy_verdict("PLAY RECAP\nh : ok=1 failed=0\n", "abc"), DeployVerdict::Unconfirmed(_)));
        let t = format!("{START_MARKER_PREFIX}abc\n{DONE_MARKER_PREFIX}abc_RC=0\n");
        assert!(matches!(deploy_verdict(&t, "abc"), DeployVerdict::Unconfirmed(_)), "no recap");
        // Another run's marker is not this run's.
        let t = format!("{DONE_MARKER_PREFIX}other_RC=0\n");
        assert_eq!(done_rc(&t, "abc"), None);
    }

    #[test]
    fn only_this_runs_output_is_read_and_a_command_echo_is_not_a_marker() {
        let echoed = "$ m=START; echo \"__ANSIBLE_DEPLOY_${m}_abc\"; cd /x\n";
        assert_eq!(output_after_start(echoed, "abc"), None);
        let t = format!("old stuff\n{START_MARKER_PREFIX}abc\nfirst\n{START_MARKER_PREFIX}abc\nsecond\n");
        assert_eq!(output_after_start(&t, "abc"), Some("second\n"));
    }

    #[test]
    fn redaction_removes_every_secret_and_skips_empty_ones() {
        let b64 = password_b64("hunter2");
        let t = format!("export X='{b64}' and hunter2 again");
        let out = redact(&t, &[&b64, "hunter2", ""]);
        assert!(!out.contains("hunter2") && !out.contains(&b64));
        assert_eq!(redact("abc", &[""]), "abc");
    }

    #[test]
    fn an_old_recap_is_ignored_in_favour_of_the_last() {
        let t = "PLAY RECAP\nold : ok=1 changed=0 unreachable=0 failed=1\n\nPLAY RECAP\nnew : ok=2 changed=1 unreachable=0 failed=0\n";
        let rows = parse_play_recap(t);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].host, "new");
    }

    /// Runs the typed lines in a real bash against a fake repo and a fake
    /// `ansible-playbook`, so the quoting, the `&&` chain, the inventory
    /// lookup, the password hand-over and the markers are exercised for real.
    /// Skipped, with a printed reason, where there is no bash.
    #[cfg(unix)]
    #[test]
    fn the_typed_lines_work_in_a_real_shell() {
        use std::os::unix::fs::PermissionsExt;
        use std::process::Command;
        if Command::new("bash").arg("--version").output().is_err() {
            eprintln!("skipped: no bash on this host");
            return;
        }
        let root = std::env::temp_dir().join(format!("ansible_deploy_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let ansible = root.join("ansible");
        for (sub, env) in [("ci", "ci"), ("gi", "gi")] {
            let d = ansible.join("inventories/aws-x").join(sub);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(
                d.join(format!("catalyst_{sub}_dynamic_inventory.aws_ec2.yaml")),
                format!("filters:\n    tag:mmodal_acct: ucd \n    tag:mmodal_env: {env} \n"),
            )
            .unwrap();
        }
        // An old copy of an environment (as aws-catalyst-uae-old is) must not
        // make the lookup ambiguous; two live copies still must.
        for (dir, env) in [
            ("inventories/aws-x-old/ci", "ci"),
            ("inventories/aws-y/dup", "dup"),
            ("inventories/aws-z/dup", "dup"),
        ] {
            let d = ansible.join(dir);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(
                d.join("catalyst_x_dynamic_inventory.aws_ec2.yaml"),
                format!("filters:\n    tag:mmodal_env: {env}\n"),
            )
            .unwrap();
        }
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let seen = root.join("seen.txt");
        let fake = bin.join("ansible-playbook");
        std::fs::write(
            &fake,
            format!(
                "#!/bin/bash\n\
                 echo \"ARGS: $*\" > '{seen}'\n\
                 while [ $# -gt 0 ]; do [ \"$1\" = --vault-password-file ] && cat \"$2\" >> '{seen}'; shift; done\n\
                 echo 'PLAY RECAP *********'\n\
                 echo 'h1.ec2.internal : ok=3 changed=1 unreachable=0 failed=0 skipped=0 rescued=0 ignored=0'\n",
                seen = seen.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        // The test directory is not a checkout, so a stand-in git answers the
        // pull every run starts with.
        let git = bin.join("git");
        std::fs::write(&git, "#!/bin/bash\n[ \"$1 $2\" = 'pull --ff-only' ] || [ \"$1 $2\" = 'checkout master' ] || exit 2\n").unwrap();
        std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();

        let run = |env: &str| -> String {
            let mut r = req();
            r.login_user = "tester".to_string();
            r.ansible_dir = ansible.display().to_string();
            r.key_path = root.join("k.pem").display().to_string();
            r.env = env.to_string();
            let lines = steps(&r, "abc").unwrap();
            // Skip the `sudo su -`; the rest is what the shell is fed.
            let script = lines[1..].join("\n");
            let out = Command::new("bash")
                .arg("-c")
                .arg(script)
                .env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()))
                .env("TERM", "dumb")
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr)
        };

        let good = run("ci");
        assert_eq!(
            deploy_verdict(&good, "abc"),
            DeployVerdict::Succeeded { hosts: 1, changed: 1 },
            "{good}"
        );
        let seen_text = std::fs::read_to_string(&seen).unwrap();
        assert!(seen_text.contains("inventories/aws-x/ci/catalyst_ci_dynamic_inventory.aws_ec2.yaml"), "{seen_text}");
        assert!(seen_text.contains("-e host=cassandra") && seen_text.contains("--check --diff"), "{seen_text}");
        assert!(
            seen_text.contains("p@ss'w\"ord $x"),
            "the password reaches ansible intact through the process substitution: {seen_text}"
        );

        let none = run("zz");
        let verdict = deploy_verdict(&none, "abc");
        assert!(matches!(verdict, DeployVerdict::Failed(_)), "{verdict:?}\n{none}");
        assert!(none.contains("expected exactly one match"), "{none}");
        let dup = run("dup");
        assert!(matches!(deploy_verdict(&dup, "abc"), DeployVerdict::Failed(_)), "{dup}");
        assert!(dup.contains("aws-y/dup") && dup.contains("aws-z/dup"), "both candidates are named: {dup}");
        let _ = std::fs::remove_dir_all(&root);
    }

    // ---- Catching a run that has stopped making progress -------------------

    fn progress(started: bool, since_ready: Option<u64>, since_start: u64, since_output: u64) -> JobProgress {
        JobProgress {
            started,
            since_ready: since_ready.map(Duration::from_secs),
            since_run_start: Duration::from_secs(since_start),
            since_output: Duration::from_secs(since_output),
        }
    }

    #[test]
    fn a_run_still_being_typed_is_not_stuck() {
        // The worker has not finished sending; logging in can be slow.
        assert!(stuck_reason(&progress(false, None, 120, 120)).is_none());
    }

    #[test]
    fn a_playbook_that_never_starts_is_caught_soon_after_everything_was_sent() {
        assert!(stuck_reason(&progress(false, Some(START_GRACE.as_secs() - 1), 60, 60)).is_none());
        let s = stuck_reason(&progress(false, Some(START_GRACE.as_secs() + 1), 60, 60)).expect("stuck");
        assert!(matches!(s, Stuck::NeverStarted(_)));
        assert!(s.message().contains("bastion tab"), "{}", s.message());
    }

    #[test]
    fn the_setup_backstop_catches_a_worker_that_never_reports() {
        assert!(stuck_reason(&progress(false, None, SETUP_CAP.as_secs() - 1, 0)).is_none());
        assert!(matches!(
            stuck_reason(&progress(false, None, SETUP_CAP.as_secs() + 1, 0)),
            Some(Stuck::NeverStarted(_))
        ));
    }

    #[test]
    fn a_running_playbook_is_never_called_never_started() {
        // Once started, how long ago everything was sent is irrelevant.
        assert!(stuck_reason(&progress(true, Some(10_000), 10_000, 5)).is_none());
    }

    #[test]
    fn a_running_playbook_that_goes_silent_is_caught_but_a_quiet_one_is_not() {
        assert!(stuck_reason(&progress(true, Some(900), 900, SILENCE_CAP.as_secs() - 1)).is_none());
        let s = stuck_reason(&progress(true, Some(900), 2000, SILENCE_CAP.as_secs() + 1)).expect("stuck");
        assert!(matches!(s, Stuck::Silent(_)));
        assert!(s.message().contains("no output"), "{}", s.message());
    }

    #[test]
    fn cancelling_a_run_that_never_started_flushes_input_and_drops_the_password() {
        let bytes = String::from_utf8(cancel_unstarted_bytes()).unwrap();
        assert!(bytes.starts_with('\u{3}'), "Ctrl+C first, so queued input is flushed");
        assert!(bytes.contains(&format!("unset {PASSWORD_VAR}")));
        assert!(bytes.ends_with('\r'));
    }
}
