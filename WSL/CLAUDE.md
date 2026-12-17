# CLAUDE.md

## Project overview

Rust-only EC2 + SSM instance explorer with CLI (`ec2_manager`) and desktop GUI (`ec2_manager_gui`, egui/eframe). The GUI embeds a terminal for interactive SSM sessions.

## Working with this repo

**The code that ships is in `WSL/`. The repo root holds a stale copy of the
same package** — same `name = "ec2_manager"`, its own `Cargo.toml`, its own
`src/`. It is not a workspace member and nothing builds it on purpose; it was
simply left behind and drifted. As of 2026-08-14 its
`src/bin/ec2_manager_gui.rs` is ~350 KB against `WSL/`'s ~1.2 MB, and three
months older.

Building it produces something that *looks* like the app and quietly is not:
it has no `build.rs`, no `assets/app_icon.*` and no `with_icon` call, so
**neither** app-icon path is wired up and the result shows the generic
Windows glyph on the taskbar. That is how it was found — a "the logo is
broken" report that was really "this binary came from the wrong directory".

A `build.rs` at the root now `panic!`s with a message pointing at `WSL/`, so
the mistake is impossible to make silently. `ALLOW_STALE_ROOT_BUILD=1`
overrides it. Nothing was deleted — the old tree is still there to read.

When the user asks to revert, restore, or reference a prior change (e.g. "change it back", "like it was before"), always check recent git history first (`git log`, `git show <sha>`, `git diff <sha>~..<sha>`) to see what was actually changed before making edits. Also check uncommitted/unpushed changes (`git status`, `git diff`, `git diff --cached`) since the relevant change may not yet be committed.

## Build commands

**A build against unconfigured assets fails** — no port forwards declared, or
an `accounts.json` / `features.json` still holding this repo's template values
— so the commands below need `ALLOW_NO_FORWARDS=1` on this tree, which ships
all three that way. One variable waives all three; see "The forwards.json
build check" and "The still-the-template check" below.

```bash
# Development build (library + CLI)
cargo build

# Development build with GUI
cargo build --features gui

# Run tests
cargo test                  # lib + CLI tests
cargo test --features gui   # all tests including GUI (550 GUI tests)

# Clippy
cargo clippy --features gui

# Full release build (Linux + Windows cross-compile)
./scripts/build_binaries.sh         # or: ./scripts/build_binaries.sh all
./scripts/build_binaries.sh linux   # Linux only
./scripts/build_binaries.sh windows # Windows cross-compile only
./scripts/build_binaries.sh test    # host-native dev build, forwards check bypassed
```

## Build status

As of 2026-09-18 (rustc 1.94.0), measured on `brandons_changes` after the
toolbar badge counts, the editable due date and Open in Jira — the measured
baseline immediately before that work was 1522 tests / 24 warnings, on the
same tree. (Before phase 1 of the resource browser this line had been stale
for months, reading 356 tests / 21 warnings.)
- **Latest, 2026-12-01 on `node-exporter-watcher`** (after the node exporter
  watcher's routing task): `cargo test --features gui` — 2483 pass, 0 fail
  (1582 lib + 3 CLI + 898 GUI). `cargo build --features gui` — one warning,
  the lib's unused `mut` (now at `config.rs:363`). `cargo clippy --features
  gui` — **47 `^warning` lines** (14 lib + 31 GUI + the two summaries), the
  same 47 as the branch's base `b53774e`; none in a line the branch added.
  Windows release cross-compile — exit 0, its only warning that same
  `config.rs` unused `mut`. The bullets below are older measurements.
- `cargo build --features gui` — one pre-existing warning (`config.rs:350` unused `mut`)
- `cargo test --features gui` — 2231 tests pass, 0 fail (1389 lib + 3 CLI + 839 GUI),
  remeasured 2026-10-28 on `disk-utilization-watcher` after the disk-utilization
  watcher's final review fixes (Windows release cross-compile exit 0; its only
  warning is the lib's `unused mut` at `config.rs:350`, not from this work).
- `cargo clippy --features gui` — no errors. **36 `^warning` lines** on that
  tree (11 lib + 23 GUI warnings plus the two per-crate "generated N warnings"
  summary lines), none in `disk_grow.rs` or in any line the branch added; the
  other lints sit in files the branch did not touch. The earlier **30**
  (28 warnings: 7 lib + 21 GUI, plus the two summaries, across 13 distinct
  lints) was measured 2026-10-19 on the pre-Grafana tree at `4e4b95b` and
  belongs to that older base, not to this branch; the difference came in
  with the base, not with the watcher. Lints counted then — lib:
  derivable_impls on Mode, too_many_arguments on sim::make_instance, three
  manual_is_multiple_of, one manual_div_ceil, one type_complexity
  (cassandra_flow); GUI: four too_many_arguments, five collapsible_if, four
  let_and_return, two manual_strip, two manual case-insensitive ASCII
  comparisons, manual `Range::contains`, a clamp-like pattern, a simplifiable
  `map_or`, one unneeded `return`. The Grafana work's one lint
  (`too_many_arguments` on `start_instance_age_poll`) is covered by
  `#[allow(clippy::too_many_arguments)]`.
- The Windows release cross-compile
  (`ALLOW_NO_FORWARDS=1 CARGO_TARGET_DIR=/tmp/ec2m cargo build --release
  --target x86_64-pc-windows-gnu --features gui`) — reverified 2026-09-18,
  exit 0, zero warnings
- Release targets — zero warnings on both Linux (x86_64-unknown-linux-gnu, via
  `build_binaries.sh`) and Windows (x86_64-pc-windows-gnu, built directly since
  the script aborts without `zip` — see below)
- **Disk space on `D:`.** A full `D:` surfaces as an opaque Cargo failure, not a
  "no space" message: `error: failed to build archive at .../libec2_manager-*.rlib:
  Input/output error (os error 5)`. Check with `df -h /mnt/d` — `WSL/target/`
  alone is ~10 GB. Either `cargo clean`, or build to the Linux filesystem with
  `CARGO_TARGET_DIR=/tmp/ec2m-test cargo test --features gui` (same trick the
  Windows cross-compile already uses for the spaces-in-path problem).
- Packaging the release zips needs `zip` on PATH **on Linux or WSL**
  (`sudo apt install zip`). **Without it `build_binaries.sh` aborts, it does
  not skip the step:** `package_linux_zip` calls `require_cmd zip`, which
  `exit 1`s — so the Linux binaries land in `dist/linux/` and the run dies
  there, *before* the Windows target is ever built. If you only need to check
  that both targets compile, build them directly (see the cross-compile note
  below) rather than running the packaging script.
- **On a Windows host there is no `zip`, and that used to end the run
  silently-in-effect.** Git for Windows ships neither `zip` nor `unzip`, so
  `package_windows_zip` hit the same `require_cmd zip` — *after* the fresh
  exes were copied into `dist/windows/` and their icon verified. What that
  leaves is today's binaries beside a weeks-old zip and `SHA256SUMS`, which
  is worse than a failed build because it looks finished; it is how a release
  went out with a zip three weeks older than the exes next to it.
  `make_flat_zip` now falls back to PowerShell's **`Compress-Archive`**,
  which is on every Windows box since Windows 10 and needs installing
  nowhere.
  - **`cygpath` is the gate, and it is also the test for "am I on Git
    Bash".** PowerShell is reachable from WSL too, but a WSL path is not one
    Windows can open — it answers `'\tmp\…' either does not exist or is not
    a valid file system path`. A WSL host therefore falls through to the
    error telling it to install `zip`.
    `test_make_flat_zip_needs_cygpath_for_the_powershell_fallback` pins that
    the gate sits *outside* the interpreter search, or WSL finds
    `powershell.exe` and takes a path it cannot finish.
  - **The payload is staged into `dist/windows/.stage` first**, and both the
    zip and the extracted folder are copies of that one list. That removes
    `unzip` from the release path entirely (Git for Windows has none either)
    and means the archive and the folder cannot disagree. It is staged in
    `dist/` rather than under `$TMPDIR` because the PowerShell fallback can
    only reach paths Windows can open — Git Bash's `mktemp` does land in the
    Windows temp directory, but that is a property of one shell rather than
    something to rely on.
  - **A run that cannot package fails and removes the stale zip.** No zip at
    all is a visibly incomplete release; last month's zip with a current
    timestamp beside it is not.
    `test_make_flat_zip_fails_loudly_when_it_cannot_package` reduces `PATH`
    to just the externals the function uses, so it exercises that path on
    every host rather than skipping on the ones that have `zip` — the old
    zip tests skip when `zip`/`unzip` are missing, which is exactly the
    machine where this broke.

### Known-good rollback point: `pre-email-readd-58a9b9a`

Tag `pre-email-readd-58a9b9a` (annotated) marks the last state verified working
**before** the Outlook access-email integration was re-added — i.e. the state to
return to if the email code turns out to be the CrowdStrike trigger after all.
It sits on the commit that added this note; the code is identical to `58a9b9a`,
which is where the verification below was run. Roll back with:

```bash
git reset --hard pre-email-readd-58a9b9a
```

Everything in the Build status section above was run against that exact commit
with a clean working tree, plus the Windows release cross-compile
(`CARGO_TARGET_DIR=/tmp/ec2m cargo build --release --target x86_64-pc-windows-gnu
--features gui`, exit 0). The tree is confirmed email-free — no hits for
`send_access_email` / `outlook` / `access_email` / `smtp` / `MailItem` outside
`target/`.

**The email code came back via `git revert 0360342` ("Removed email code.").**
That restored `ACCESS_EMAIL_WALKTHROUGH.md`, four PowerShell assets
(`send_access_email.ps1`, `outlook_verification.ps1`, `test_access_email.ps1`,
`test_headless_encrypt.ps1`), the `access_email` block in `features.json`, the
`AccessEmailConfig` struct in `features.rs`, the GUI wiring, and the
`build_binaries.sh` hunk that copies `send_access_email.ps1` next to the GUI exe.

It conflicted in three files — `assets/features.json`, `src/features.rs`,
`src/bin/ec2_manager_gui.rs` — purely because each had grown new sections under
the alerts / Vault IAM / personal-scripts work. Every conflict was additive
(keep both sides); nothing from either side was dropped. The PowerShell assets,
the walkthrough, and the `build_binaries.sh` hunk applied clean.

Earlier email history, if it ever needs untangling again: `5e03e93` (initial),
`3dc603d` (logic), `050a4b9` (switched to the manual copy-a-command button —
this is the version that came back), `ccb3104` (the last pre-removal commit that
*has* the code).

**Why it was removed:** CrowdStrike quarantined the app, so `2c9a8e6` stripped
email as a test. It still quarantined afterward, so email was ruled out as the
cause; `2c31e8c` then reset the branch to the pre-email baseline `c51a397` for a
clean test target. Tag `pre-rollback-2c9a8e6` preserves the old tip.

### Access email (post-create)

Restored on 2026-08-04 by reverting `0360342`, then made automatic again. After
a Bastion New User run *where the PEM was saved*, the GUI spawns
`send_access_email.ps1` itself (`start_access_email`, Windows only), and the
result popup shows a status line fed by the script's stdout marker. The **✉ Send
Email Command** menu remains as a manual fallback that copies a ready-to-run
command per terminal.

- **The send path requires all of:** one identified recipient, that entry being
  a real Exchange **directory user**, its address in an
  `access_email.email_domains` entry, the address matching
  `email_local_format`, and encryption reading back confirmed. Anything else
  opens the draft. The attachment is a private key — do not relax this.
- **`Recipient.Resolve()` is not a reliable ambiguity test.** It returns `True`
  for a name several people share, quietly taking the nickname/autocomplete
  entry. Preferred gate is an LDAP **ANR** query (`(anr=<name>)`) — the same
  resolution behind Outlook's suggestion list — requiring exactly one match,
  after which the mail is addressed **by SMTP**, never by display name.
- **But LDAP is unavailable on an Entra-ID-only machine, and that is normal.**
  `DirectorySearcher` cannot even bind with no on-prem AD (`dsregcmd` shows
  `DomainJoined : NO`); Outlook still works because it reaches Exchange Online
  over HTTPS, which says nothing about LDAP. So `matches=-1` **falls back** to
  Outlook resolution rather than disabling the feature — an earlier version
  failed closed here and would have sent nothing at all on such a machine.
  What keeps the fallback safe is `dir_user`: a local Contact or saved one-off
  address is refused outright, which is the specific path by which a stale
  personal entry receives a private key.
- **The Outlook GAL is not a substitute counter.** Measured at ~152,000 entries
  on a real tenant — scanning it per send is not viable.
- **`email_domains` and `email_local_format` are layered, not redundant.** The
  domain check catches an out-of-org address (a stale local Contact); the local
  format catches an *in-domain* address belonging to a different person with a
  similar name — `test.user` must resolve to `tuser@`/`tuser2@`, not
  `testuser@`. Blank disables either check.
- **`email_local_suffixes` widens the shape without weakening it.** Some staff
  carry a marker in the address itself — a contingent worker as `tuser.cw@` —
  and the plain `flast` rule rejected them, so every such create opened a draft
  instead of sending. Configured suffixes are accepted *alongside* the bare
  form (`^tuser\d*(\.cw)?$`), never instead of it: one directory holds both
  kinds of user. They are **also probed** — `expected_email_locals` emits the
  bare and the suffixed form at every numeric rank — because the shape check
  and the probe must agree, or the mailbox is found by an address the check
  then rejects. Values are taken literally (no dot is assumed) and escaped into
  the regex, since `.` is a wildcard and `".cw"` unescaped would accept
  `tuserXcw@`. Blank restores exactly the old behaviour.
  - **The probe list doubles per suffix**, and its ordering (`tuser`,
    `tuser.cw`, `tuser2`, `tuser2.cw`…) is what the probe log reads back.
  - **A person with two *separate* mailboxes — `tuser@` and `tuser.cw@` with
    different primary SMTP addresses — is now `PROBE ambiguous`** and gets a
    draft rather than an unattended send. That is the correct answer (nothing
    here can say which is theirs), but it is a new way for someone who sent
    fine before to stop sending. Aliases on one mailbox still collapse, since
    the probe dedupes by `PrimarySmtpAddress`.
- **Two EDR constraints in the spawn are load-bearing.** The script is run from
  the file **next to the exe** — never written to `%TEMP%` and run from there —
  and `-WindowStyle Hidden` is not used. Both are patterns EDRs quarantine on
  sight. `build_binaries.sh`'s `package_windows_zip` copies the script beside
  the exe rather than embedding it, for the same reason.
  The console window is still suppressed, by `CREATE_NO_WINDOW` on the spawn —
  an ordinary Win32 process-creation flag, and what every other child process
  here already uses (`run_fed_script`, `open_in_browser`, the tunnels). That is
  the substitution to keep: no console *and* no flagged PowerShell switch.
  Until 2026-08-13 this one spawn lacked the flag, so a PowerShell window sat
  over the result popup for the length of the Outlook run.
  (History worth knowing: `050a4b9` removed auto-run believing it triggered
  CrowdStrike; `2c31e8c` later found the app was still quarantined with *all*
  email code gone, so email was never the trigger.)
- **`-Quiet` is only for the auto-run path.** It suppresses the script's own
  message boxes because the GUI renders the outcome; the copied manual command
  omits it, since nothing is watching a command pasted into a terminal.
  `the_copied_command_never_carries_quiet` guards this.
- **`access_email_args` is shared** by `build_email_command` and
  `launch_access_email` so the copied command and the spawned one cannot drift.
- Values are interpolated into single-quoted arguments, and the two shells
  escape an embedded quote differently (`'a'\''b'` for bash, `'a''b'` for
  PowerShell). `build_email_command_quotes_apostrophes_per_shell` covers it.
- `EmailStatus` and `parse_email_marker` carry
  `#[cfg_attr(not(target_os = "windows"), allow(dead_code))]` — only the
  Windows build constructs the non-`Sending` variants, and the Linux dev build
  must stay warning-free without weakening the check where it ships.
- `launch_access_email` returns `std::result::Result` spelled out, because the
  crate's own `Result<T>` alias (`src/error.rs`) takes one parameter and is in
  scope. This only fails on the Windows target, so **cross-compile before
  trusting a change here.**
- The `encrypt_*` values are tenant-specific and discovered with
  `outlook_verification.ps1` / `test_headless_encrypt.ps1`; the shipped
  `encrypt_template_guid` is an all-zeros placeholder that must be replaced.
  See `ACCESS_EMAIL_WALKTHROUGH.md`.

### Windows cross-compile and spaces in the repo path

The mingw `dlltool` does not quote the paths it passes to the assembler, so it
fails outright when Cargo's build directory contains a space — as it does when
the repo lives under `/mnt/d/Work Projects/...`. It is invoked for any crate
using raw-dylib imports (e.g. `chrono` → `windows-link`), so this breaks the
whole Windows target with an opaque "dlltool could not create import library"
error.

`build_binaries.sh` handles this: when `ROOT_DIR` contains a space it sets
`CARGO_TARGET_DIR` to a space-free scratch dir (`/tmp/ec2-manager-build/target`)
and copies artifacts out to `dist/` as usual. If you cross-compile by hand,
do the same:

```bash
CARGO_TARGET_DIR=/tmp/ec2m cargo build --release --target x86_64-pc-windows-gnu --features gui
```

## Architecture notes

### Scripts wait for the prep terminal to finish

Every Scripts run that logs in to a box (Bastion New User / Delete / Restore,
Vault IAM, Vault Health, Ansible Deploy / the node-exporter and Filebeat
playbooks) runs through `run_script_worker`. It used to treat **the first
prompt redraw** after the prep as "prep finished". The prep is about ten
commands and each one redraws a prompt — measured on a real bash: ten redraws
before the last command completed — so the next step was typed into a shell
that was still prepping, and the two interleaved. A second, automatic prep
(`initial_match`, which fires on the first sight of `root` / `ec2-user`) could
start at any step of a run and collide the same way.

- **The end of the prep is now observable.** `prep_terminal_command` is
  followed by `PrepGate::marker_command`: a `printf` that prints
  `__PREP_OK_<nonce>__` inside a terminal-title escape (nothing is drawn), then
  `clear`. The output loop hands every chunk to `session.prep.feed`;
  `wait_idle` returns when the marker has been seen. The marker is assembled
  by the remote shell (`printf ... %s`), so the echoed command line never
  contains it — `the_echoed_command_line_does_not_complete_the_gate`.
- **The worker waits for it, never for a guess.** `PREP_SETTLE` (a fixed 800 ms
  sleep) is gone. After the marker the worker waits for the shell to go quiet
  (`PREP_QUIET`, 400 ms) because the prep's closing `clear` redraws one more
  prompt, which would otherwise be mistaken for the next step finishing.
- **Before the first step and before every step** the worker waits for no prep
  to be in flight, so a run that starts the instant the automatic prep fires
  waits for it instead of typing into it.
- **A script owns the prep for its session.** Spawning a run sets
  `ps1_auto_sent`, so the automatic prep cannot start mid-script. A run with no
  prep step of its own (Vault IAM) on a session nobody has prepped gets one
  first (`needs_prep`), which is what the automatic prep used to do for it.
- **Bounded, never a hang.** `SCRIPT_PREP_WAIT` (30 s). If the marker never
  arrives the gate is released, the log says `prep marker missed ... (TIMEOUT)`
  and the run carries on — the same trade the prompt waits already make.
- **Tested against a simulated shell**, not by source scans alone:
  `a_step_is_never_sent_while_the_prep_terminal_is_still_running` reproduced the
  bug (the next step went out 503 ms before the prep finished) and passes now.
  Not tested against a real SSM session; see the log lines
  `prep terminal finished in Nms` for the real timing.

#### A stuck Ansible run ends instead of ticking

`poll_agent_rem_node_run` used to end a job only on its DONE marker, a closed
tab, a session that never opened, or the one-hour cap — so a terminal disturbed
before the playbook started left the row at "Logging in to the bastion…" with
the timer running for an hour. `ansible_deploy::stuck_reason` (pure, tested)
now ends it:

- **Never started:** `START_GRACE` (45 s) after the script worker reports it has
  typed everything (and, for a later playbook, after the previous one ended), or
  `SETUP_CAP` (5 min) if the worker never reports. The tab gets Ctrl+C — which
  flushes still-queued input so a deploy that "never started" cannot fire later
  — and `unset` of the vault password variable (`cancel_unstarted_bytes`).
- **Went silent:** a started run whose terminal text has not changed for
  `SILENCE_CAP` (15 min). Reported, **not cancelled**: it may still be running.
- **"Started" is sticky** (`AgentRemNodeJob.started`). The terminal keeps 2,500
  lines and a long run's START marker scrolls out; reading "not on screen" as
  "never started" would Ctrl+C a healthy playbook.
- Every unfinished job is ended `Unconfirmed` with the reason, so the dialog
  row, the log and (minimized) the chip all say it failed.

### Minimizing dialogs (the `-` button and the chips)

Every working dialog has a right-aligned `-` as the first row of its body
(`minimize_row`). Minimizing hides the window and leaves a **chip** in the top
bar, right of Edit (`render_dock_chips`); clicking the chip restores the
dialog where it was. Nothing re-opens a minimized dialog on its own, and
nothing is persisted: minimized state is session-only. Spec:
`docs/superpowers/specs/2026-11-30-dialog-minimize-design.md`.

- **The state is `ec2_manager::dialog_dock::DockedDialogs`** (pure, no egui,
  tested in the lib) on `App.dock`. A dialog is keyed by a **stable string**
  (`"vault_health"`, `"jira_ticket:ABC-1"`), never its title: some titles
  carry an instance name or gain a summary.
- **The three calls at a call site**, placed immediately before the
  `egui::Window::new(...)` statement: `dock.begin(&key, title)` (false means
  minimized: put the state back and `return`/`continue`), `.id(Id::new(key))`
  on the window, and `minimize_row(ui)` first in the body, with
  `dock.minimize(&key)` after the `.show(...)`. **`egui::Window::new` stays at
  the call site** — the source scans match it.
- **Entries live only while their dialog calls `begin` each frame.**
  `begin_frame` / `end_frame` in `update` sweep the rest, so a dialog whose
  gate closed (or whose state was dropped) loses its chip even while
  minimized. The dialog's own gate re-check stays authoritative.
- **Progress must not live inside the `.show` closure, and the `begin` check
  goes AFTER anything that has to keep running while hidden** (draining a
  worker channel, polling a login test). `render_disk_script_dialog` drains
  its channel before `begin` for exactly this reason.
- **A chip flashes only for dialogs that stay open while they work** (Disk
  Utilization Check, Bastion User Sync, Cassandra Cert, Instance Protection,
  Fix Missing Agent Info / Ansible Deploy). `dock.set_running(key)` pulses it
  yellow, `dock.report(key, Good | Bad, detail)` flashes it green or red until
  the dialog is restored. `report` is a no-op unless the dialog is minimized
  and for a key that is not on screen, so a result for a closed dialog cannot
  revive a chip. Chip text differs per status (`[-]`, `[...]`, `[ok]`, `[!]`);
  colour is never the only signal.
- **Launchers are minimize-only.** Bastion New User / Delete / Restore, Vault
  IAM and Vault Health Check set their dialog state to `None` on Run — the run
  continues in terminal tabs and ends in a separate popup — so there is no
  dialog left to flash. Same for Schedule restart (a form).
- **Not minimizable** (`NO_MINIMIZE_FNS` in the tests): decisions, confirms
  whose tick is the guard (ASG capacity, instance refresh), result popups, the
  Scheduled restart window (it deliberately cannot be dismissed), and
  everything inside `update`. A new window must be docked or added to that list
  on purpose: `every_window_is_docked_or_a_listed_decision_popup`.
- **A minimized Jira Tickets or On-Call Alerts window releases its badge-poll
  flag.** Those polls stand down "while the window is open" because the window
  refreshes itself; a hidden window does not.
- **Opening a minimized dialog restores it.** Every opener and toggle calls
  `reveal_if_minimized(key)`: singletons (Disk Utilization, User Sync, Vault
  Health, Cassandra, Manage Accounts, the toolbar Jira / Alerts / Port Forwards
  buttons...) restore the existing dialog and return, so a running job and
  typed text survive; row-specific ones (Open in VS Code, connection setup,
  add forward, Instance Protection, the script editor) restore the key and
  then replace the dialog with the new request. Without this a menu click on a
  minimized dialog did nothing, or the toolbar button *closed* it.
- **egui never forgets a hidden window's layer**, so `close_top_window_on_escape`
  skips minimized tickets and alerts; otherwise Escape pressed in a terminal
  would close a window nobody can see.
- **Anything a loop takes out of a window's state before `begin` has to be put
  back on the minimized path** (`render_jira_ticket_windows` takes its four
  editors first). Hiding must never discard typed text.
- **A failure is sticky and a refused start is not "running".** `report` will
  not turn a Bad chip Good (a failed disk upgrade is followed by a successful
  re-check); `set_running` is called only once a worker really starts, and
  `clear_running` covers a forgotten job.
- **Cassandra reports from the accepted-event path only**
  (`cassandra_event_verdict`, called after the stale-event branch returns), so
  a forgotten job's late event cannot flash a chip.

### Windows embedded terminal

The GUI uses ConPTY (via `portable-pty`) exclusively for embedded terminal sessions. Only PowerShell 7, Windows PowerShell, and Command Prompt are supported as embedded shells on Windows. Git Bash/MSYS2/winpty are **not** used for embedded sessions.

Key functions:
- `filter_embedded_terminals()` in `ec2_manager_gui.rs` — restricts to PowerShell7/WindowsPowerShell/Cmd
- `spawn_pty_session_blocking()` — spawns all sessions via `native_pty_system()` (ConPTY on Windows)
- `pty_command_for_context()` — spawns `aws` directly with SSM args in live mode
- `resize_pty_session()` — propagates resize to both vt100 parser and PTY master

#### Ctrl+C — the highlight outside the terminal, or the shell's interrupt

The summary line above the terminal (`Instance: name (i-…)  Private IP: …`) is
a plain `ui.monospace`, and **egui labels are text-selectable by default**, so
a user can drag-highlight the instance id there. Highlighting a label does not
take focus off the terminal — typing still goes to the shell — so the terminal
was converting that Ctrl+C into an interrupt. `terminal_copy_action` is the one
place the three cases are decided:

| keys | with | action |
|---|---|---|
| Ctrl+Shift+C | — | copy the terminal's **own** drag-selection |
| Ctrl+C | a highlight outside the terminal | egui's copy; the shell gets nothing |
| Ctrl+C | nothing highlighted | ETX (0x03), the shell's interrupt |

- **The terminal's own drag-selection deliberately does *not* make Ctrl+C a
  copy.** Only a highlight *outside* the terminal does. A selection sitting in
  the scrollback is easy to forget about — leave for the Inventory tab, come
  back, and a Ctrl+C meant for a runaway command would silently copy instead.
  Terminal selections copy with Ctrl+Shift+C and right-click, as before.
- **egui emits `Event::Copy` and nothing else** for Ctrl+C — `egui-winit`'s
  `is_copy_command` returns early, so no `Key::C` follows, and the event
  carries no modifiers. Hence reading `ctx.input(|i| i.modifiers)` separately.
  `copied_selection` still guards the `Key::C` arm for a backend or keyboard
  layout that does emit one.
- **"Is something highlighted outside the terminal" is egui's own state** —
  `LabelSelectionState::has_selection` via `ctx.with_plugin`
  (`outside_highlight_active`). egui already clears it when the pointer is
  pressed anywhere that is not a label, so clicking into the terminal drops it.
- **Typing into the terminal clears that highlight**
  (`key_event_drops_outside_highlight`), so what is highlighted on screen is
  always what Ctrl+C would copy — the user re-highlights to copy again, and
  Ctrl+C goes back to interrupting. **Ctrl+C itself never clears it**: it is
  the one key that reads the highlight. A key the terminal ignores
  (Ctrl+Shift+C, a bare modifier) sends no payload and so is not typing.

### App icon — two places, both needed

The "e" glyph is set **twice**, and the two cover different things. Losing
either one is a bug that only shows up in some of the places an icon appears.

- **`assets/app_icon.png` → `ViewportBuilder::with_icon`** is the *live
  window*: the taskbar button while running, alt-tab, the title bar. eframe
  applies it with `WM_SETICON` once the window exists.
- **`assets/app_icon.ico` → the exe's Win32 resource**, embedded by
  `embed_windows_icon()` in `build.rs`, is the *file on disk*: Explorer, the
  Start menu, and a **pinned taskbar shortcut**. None of those ever run the
  app, so none of them can see the `WM_SETICON` one.

**The app used to set neither.** What it was showing was eframe's own fallback
(`load_default_egui_icon`, `eframe/data/icon.png`) — which is where the glyph
came from, and `assets/app_icon.png` is a byte copy of it so nothing changed
visually. Depending on a fallback meant the icon was a crate default one bump
away from changing, and the exe had no `.rsrc` section at all, so anything
reading the file got the generic executable glyph.

- **`rc.exe` is almost never on PATH, and that is the ordinary state of a
  Windows box.** The Windows SDK's `bin` directory is added to PATH by the
  Visual Studio **developer prompt** and by nothing else, so a build run from
  Git Bash, PowerShell or an IDE links MSVC binaries perfectly happily and
  then cannot find the resource compiler sitting next to the linker it just
  used. That is what shipped the second icon-less release:
  `app icon not embedded: no resource compiler found (tried rc.exe, llvm-rc)`,
  one warning line in the middle of a build log. `installed_resource_compilers`
  now probes for it — `WindowsSdkVerBinPath` / `WindowsSdkDir`, then
  `%ProgramFiles%\Windows Kits\{10,8.1}\bin`, newest version first and the
  host's own architecture first, then LLVM's `llvm-rc.exe`. SDK version
  directories are compared **componentwise**, because as text `10.0.9.0`
  sorts above `10.0.22621.0`.
- **`REQUIRE_APP_ICON=1` turns the soft warning into a build failure**, and
  `build_binaries.sh` sets it for every Windows target. Soft is right for a
  developer and wrong for a release; a `cargo:warning` scrolls past, which is
  the whole mechanism by which this has now happened twice.
  **It matters more than `verify_windows_icon`**, which is only the backstop:
  that check needs `objdump`, and a Git Bash host has no binutils — so on the
  exact machine this went wrong, the check aborted the release with
  `no objdump found` and could not answer the question at all. The verifier
  now also looks in rustup's `llvm-tools` component and in LLVM's install
  directory, and its error says plainly that `SKIP_ICON_VERIFY=1` bypasses
  **that check only** — the build itself still refuses.
- **The resource compiler differs per target env, and both are supported.**
  `windres` emits a COFF `.o` for `*-pc-windows-gnu`; `rc.exe` (or `llvm-rc`)
  emits a `.res` for `*-pc-windows-msvc`. Only the tool and its arguments
  differ — the run-and-link loop is shared, so how the result reaches the
  linker cannot drift between the two. MSVC was unsupported until 2026-08-14,
  which mattered because `build_binaries.sh` picks the **MSVC** target on any
  non-Linux host: a Windows-native build got the window icon and no file
  icon.
- **`windres` runs from `OUT_DIR` on bare filenames.** Same hazard as the
  `dlltool` one below: the repo path has a space in it. The `.ico` is copied
  next to the generated `.rc` so no path is ever passed.
- **The step still fails soft** — no resource compiler, an unknown target env,
  a bad run — as a `cargo:warning`. An icon must not break a *developer's*
  build. **A release is different:** `verify_windows_icon` in
  `build_binaries.sh` re-reads the exe it just copied and `exit 1`s unless it
  has a `.rsrc` section of at least half the `.ico`'s size. That is where the
  hole was — every way of losing the icon is silent, and a `cargo:warning`
  scrolls past in a build log. `SKIP_ICON_VERIFY=1` overrides it for a host
  with no `objdump`. Set alongside
  `the_windows_icon_resource_carries_the_shell_sizes`, which checks the
  *asset*; this checks the *artifact*.
- Only `ec2_manager_gui` gets it (`rustc-link-arg-bin`); the CLI is a console
  tool.
- The `.ico` carries 16/24/32/48/64/128 as DIB and 256 as PNG. 16 is the
  taskbar size and 256 is Explorer's large-icon view; Windows scales badly
  when the nearest entry is far off.
- `strip = true` does not touch `.rsrc` — verified on the release
  cross-compile.

**A pinned shortcut can still look stale**, and that is Windows, not the
build: it caches by exe path, and `build_binaries.sh` renames each release to
`ec2_manager_gui_${APP_VERSION}.exe`, so a pin made against an older version
points at a file that is no longer there. Re-pin after upgrading.

### On-call alerts (Alerts button)

`src/alerts.rs` fetches the Jira Service Management Operations alert feed
(`https://api.atlassian.com/jsm/ops/api/<cloud_id>/v1/alerts`). The GUI's
**Alerts** button (left of Close All, Connections toolbar) opens a window that
polls it every 10s and renders the rows in the user's **local** timezone — the
API reports UTC.

Two things that are easy to get wrong:

- **Account / Environment / App are not top-level fields.** They arrive as
  `"Key: value"` strings inside each alert's `tags` array (`"Account: 1234…"`,
  `"Environment: Dev"`). `Alert::from_raw` splits them out, matching the key
  case-insensitively and splitting on the *first* colon only — otherwise a
  sibling tag like `"Metric: Global-Request-Time-(seconds)"` gets misread.
- **HTTP goes through `curl`,** not a linked HTTP stack (consistent with how the
  app shells out to `aws`). Credentials are written to curl's **stdin**
  (`-K -`), never argv, so the API token never appears in the process list.
  `curl.exe` ships with Windows 10 1803+. That request lives in
  **`src/atlassian_http.rs`**, not here: the Jira issue calls behind the Jira
  Tickets button use the same token, and one definition of how a token reaches
  curl is worth more than two modules that each look right. `alerts.rs`
  re-exports `ApiCall` / `recent_api_calls` / `clear_api_calls` so the Logs tab
  still reaches them as `alerts::…`.

Its **Pingdom** entry is the second watcher — see "Pingdom: acknowledge, wait
ten minutes, escalate" below.

The `alerts` section of `assets/features.json` (compiled in) carries only
`allowed_users` — the list of OS usernames that see the button (`["*"]` =
everyone, `[]` = nobody; the shipped default is `[]`, so the button is hidden
until an admin opts users in). The Atlassian cloud id, email and API token are
**not** fields there and must never become fields there — that file is
committed, so none of the five JSM/Opsgenie values (cloud id, email, token,
JSM schedule id, Atlassian account id — plus the Opsgenie API key) may live in
it. They resolve environment → Windows Credential Manager only, via
`src/jsm_auth.rs` (`load_auth`, `resolve_id`); see `scripts/store_jsm_credential.ps1`
or the `cmdkey` one-liners in its header to store them. The email + API token
pair lives in the Credential Manager target **`ec2_manager/jsm_api_key`**
(username = email, password = token); it was `ec2_manager/jsm` until
2026-12-17, so an older machine must re-store it or Alerts and Jira report no
API token. The Opsgenie key target is separate and nothing reads it yet. The button also stays
hidden when that resolution comes back incomplete — it fails closed, like
`allow_delete_user`. `Features::alerts_visible_for` takes the resolved
`AlertsAuth` as a parameter rather than looking it up itself, because
resolving it is a `CredReadW` per field; the GUI resolves it once at startup
(`resolved_alerts_auth` in `App::new`) and reuses that one value for the
button gate, the reaper startup gate, and every later alerts-API call — never
per frame.

`JIRA_TOKEN` (and `ATLASSIAN_EMAIL`, `CLOUD_ID`, `SCHEDULE_ID`, `MY_ID`,
`OPSGENIE_API_KEY`) in the environment always overrides whatever is stored in
Credential Manager.

`assets/scripts/alerts_10min.sh` is the standalone bash equivalent (curl + jq,
same tag parsing, same local-time conversion) for terminal use.

#### The count on the Alerts button

The button reads **`Alerts (2)`**, amber-filled, whenever anything is open,
and plain `Alerts` when nothing is. `alerts_button_label` owns that, so what
the button says is settled by a test rather than by reading a render.

- **It counts open alerts, not rows.** It used to read `rows.len()` off the
  Alerts *window*, which is wrong twice over: that window is shut almost all
  the time, so the number was simply absent — and when it was open its rows
  carry closed history on purpose (that is what the lookback is for), so a
  settled night counted as a busy one. `alerts::open_count` is the definition
  now, and `alerts::is_open` is the one place "open" is decided.
- **An acknowledged alert still counts.** `acked` is a real third status on
  this tenant and an acknowledged alert is precisely one somebody is
  *working*; only `closed` takes a row off the button. The same distinction
  `reaper::alert_is_closed` turns on, and the same one that makes
  `fetch_recent`'s window govern closed alerts only.
- **`start_alerts_badge_poll` is what makes it true before you look.** One
  thread, `ALERTS_BADGE_POLL` (60s), calling `alerts::fetch_open_alerts` —
  `fetch_open`'s bounded `status:open` pass on its own, not `fetch_recent`,
  which would walk up to `MAX_PAGES` of closed history for a number that has
  no use for it. A minute rather than the ticket poll's five: an
  unacknowledged page is time-critical in a way a ticket list is not.
- **It polls before its first sleep**, unlike `start_jira_background_poll`. A
  page that came in overnight belongs on the button when the app comes up,
  not a minute later.
- **It stands down while the window is open** (`alerts_window_open`), whose
  10-second refresh already answers the question — and that fetch feeds
  `alerts_open_count` itself, so there is one number whichever is running.
  The flag is stored **once per frame from the window state**, not at each
  toggle: four places close that window and a flag set at each of them is a
  flag one of them forgets.
- **It is started from the first `update`, not from `App::new`**, because
  that is where a real `egui::Context` exists. Without one the thread
  delivers a count and never wakes the UI to draw it — the same mistake the
  tunnel banner, the power status line and the resource TTL each made in
  turn. `alerts_badge_poll_started` makes it a no-op thereafter.
- **A failed poll leaves the previous count alone** and is logged **once per
  change**, like `report_reaper_reason_change`: "no alerts" and "could not
  ask" are different answers and only one is good news, and a site whose
  token expired would otherwise write a line a minute for as long as the app
  is open. Its own channel, deliberately not `alerts_tx` — that one is
  generation-stamped so an "Acknowledge all" run can drop replies it has
  overtaken, and a count has no part in those rules.
- **Zero shows no number at all.** `(0)` in brackets reads as a thing to look
  at, and the whole point of this badge is that it is only there when
  something is. The Jira one is the opposite, and deliberately so — see below.

#### The alert window (click an alert's id)

Clicking the `#id` in the Alerts list opens that alert in its own window,
several at once, keyed on the alert id — the same shape as the Jira ticket
windows, and `move_to_top` rather than a duplicate when it is already open.

- **It reads the alert in full, by id.** `fetch_latest` omits `description`,
  which is the field the window exists to show — the same trap the reaper poll
  fell into (see "The poll always reads the alert in full"). Never rendered
  from the list row.
- **Links are pulled out rather than left to be hunted for.** These alerts are
  machine-generated and the useful link — a Grafana panel, a runbook — arrives
  buried in the description or in an `extraProperties` value, never in a field
  of its own. `alerts::extract_links` scans message, description, properties
  and tags, dedupes, and **trims trailing punctuation**: a link at the end of a
  sentence or inside brackets otherwise carries a `.` or `)` that is invisible
  until someone pastes it. The `{{extraProperties}}` template key is skipped,
  as everywhere else here, or every link is listed twice. Each gets the
  Inventory table's own `paint_copy_button`.
- **Acknowledge has no on-call gate.** That rule belongs to the unattended
  watchers, which must not silence a page nobody has taken; a person clicking
  the button has taken it. "Acknowledge all" has never consulted the schedule
  either.
- **One scroll area, nothing inside it with a fixed height** — the constraint
  the ticket window records, for the reason it cost a layout bug there.

#### Escape closes the topmost ticket or alert window

`close_top_window_on_escape` runs **after** both sets of windows are drawn,
and that ordering is what gives the precedence for nothing: the `@` mention
dropdown consumes Escape with `consume_key` during its own render, and a
consumed key is gone from the queue — so Escape dismisses the dropdown when
one is open and closes the window when none is.

- **Only the topmost window, and only if it is one of ours.** Escape with the
  Alerts list or Port Forwards on top must not reach past them and shut a
  ticket window the user cannot see. `ctx.top_layer_id()` is matched against
  each window's own `Id`.
- **Closing keeps an unsent comment draft** (`stash_jira_draft`), restored by
  `open_jira_ticket`. Escape is easy to press, and binning what somebody had
  typed is the same silent loss the failed-post path already refuses to allow.
  **Both close routes stash** — the X and Escape must not differ — which is
  why the ticket list is drained rather than `retain`ed.
  The picked mentions travel with the draft, or a restored `@name` would post
  as literal text.

#### The window governs closed alerts only

`fetch_recent`'s window used to filter **every** row by `createdAt`, so an
alert acknowledged two hours ago and never closed vanished from a one-hour
window — found by having to widen the window to 4 hours to see a live
incident. `retain_in_window` now keeps any alert whose `status` is not
`closed`, whatever its age; the window applies to closed alerts, which are the
history it exists for.

- **`acknowledged` is not `closed`.** They are separate fields, and acking is
  what you do to an alert you are *working*. Only `status` says it is over.
  That distinction is the whole bug.
- **Open alerts come from a second pass** (`fetch_open`, `query=status:open`),
  not from walking the main feed further. That walk has no bound — one
  forgotten open alert would drag it to `MAX_PAGES` on every 10-second
  refresh — while this asks the API for exactly the rows wanted, so
  `OPEN_MAX_PAGES` is 4.
- **It re-filters by status client-side**, so an API that ignores `query`
  costs coverage (the open alerts among the newest few pages) and never
  correctness (closed rows leaking past the window).
- **A failed open pass degrades to the windowed results** rather than failing
  the fetch. Losing the whole window because one extra request failed is the
  worse trade; it is the behaviour this had before open alerts were pinned.
- **`page_is_past_cutoff` returns false for a page with no parseable
  timestamp.** Nothing on it says anything about the cutoff, and stopping
  there would end the walk on one malformed page.
- An unparseable timestamp is still kept whatever its status — better a
  visible odd row than a silently missing alert.

#### The Jira Alerts API trace (Logs tab)

The Logs tab carries a **Jira Alerts** checkbox that shows the last 5 calls to
the on-call alerts API — endpoint with query, ok/failure detail, duration and
response size, newest first.

- **Recorded at `curl_request`**, the single chokepoint every alerts call goes
  through (`fetch_recent`'s paging, `fetch_latest`, `fetch_alert`,
  `acknowledge_alert`, `fetch_on_calls`). Adding an endpoint traces it for free;
  bypassing that function is what would make a call invisible.
- **Only the newest call keeps its response body.** Recording a call drops the
  previous one's, so at most one is ever resident — a page is up to 50 alerts
  and the app does not control how large that is, so holding five would be
  unbounded in practice. Older rows keep `bytes`, which is then the only thing
  left saying how much came back.
- **A failed call is recorded *with* its body.** `--fail-with-body` leaves the
  API's own explanation on stdout, and that is the thing worth reading.
- **Nothing here can carry the token.** Credentials reach curl on stdin via
  `-K -`, never argv or the query, which is what makes the URL safe to render
  and to copy. `the_trace_line_cannot_carry_the_api_token` pins it, so a change
  that moved credentials into the query fails a test rather than putting them
  on screen.
- **Gated by `alerts_visible_for`** — the same gate as the Alerts button, so
  being off `alerts.allowed_users` (or an unconfigured site) hides the
  checkbox. `render_alerts_api_trace` re-checks it rather than trusting the
  checkbox state alone.
- The trace lives in a process-wide `OnceLock<Mutex<VecDeque<_>>>`, so its
  test is deliberately **one** test — split up, the cases would race under the
  parallel runner and pass or fail by scheduling.

#### Reaper remediation: the four `docker ps -a` snapshots

A remediation now photographs the box four times — before anything is touched,
straight after `up -d`, then again at **+1m** and **+5m** — and the whole thing
lands in the log. The verdict is still read from `compose ps` and nothing about
that changed; these are evidence for the human who reads the run afterwards.

- **The first two live in `reaper_fix.sh`** (its `snapshot` helper), the last
  two in `reaper_docker_ps.sh`, sent as their own `send-command`s by
  `spawn_reaper_snapshots`. **They cannot be one script.** The fix runs under
  `send_command_timeout` (90s shipped), so sleeping five minutes inside it
  would cut the invocation off before the `compose ps` block was ever read and
  turn every remediation into `Indeterminate` — with the fix having run.
- **Nor can they block `run_reaper_remediation`.** That would hold a failed
  fix's escalation back by five minutes, which is the one cost an on-call path
  must not pay for a diagnostic. So the follow-ups are a detached thread and
  the verdict is decided on exactly the schedule it always was.
- **`-a`, not a bare `ps`.** An exited container is the interesting case, and
  it is the one a bare `docker ps` does not list at all — the log would say
  "no containers" about a box full of dead ones.
- **Both listings are capped at 4000 bytes** (`head -c`).
  `get-command-invocation` truncates StandardOutputContent at 24KB and the
  verdict block is at the *end* of the fix's output, so an unbounded listing on
  a busy box pushes the one machine-read block off the cap.
- **The snapshot markers are deliberately not a superstring of
  `__RE_PS_BEGIN__`.** `parse_verdict` requires that marker exactly once and
  calls any other count untrustworthy, so a rename that made them collide would
  make every run unreadable. `snapshots_do_not_disturb_the_verdict` pins it.
- **The follow-ups run on every outcome except `__RE_NODIR__`**
  (`reaper_follow_ups_due`) — a failed `up -d` and a send-command that never
  answered included, because "did anything answer on that box a minute later"
  is most worth asking exactly then. `__RE_NODIR__` is the honest exclusion:
  nothing was touched, so there is nothing to watch settle.
- **The label reaches the follow-up script as a prepended shell assignment**
  (`RE_SNAP_LABEL='+1m'`), because the body is handed over base64'd on bash's
  stdin and there is no argv to put it in. It is always one of the literals in
  `REAPER_SNAPSHOT_DELAYS`, never user text.
- **The narration moved off stderr.** `run_reaper_remediation` used to
  `eprintln!` the ack, the last look and the verdict, so the only account of an
  unattended `compose down`/`up -d` on production went somewhere nobody reads.
  It now sends `ReaperEvent::Note` / `ReaperEvent::Transcript` and
  `poll_reaper_events` logs them. The transcript is reported **before** the
  verdict — a conclusion that arrives ahead of its evidence reads as a
  conclusion with nothing behind it.
- **`reaper_transcript_lines` emits one log entry per line**, not one entry
  holding a blob, so the level filters, the Find box and `MAX_LOG_LINES` behave
  as they do for every other line. It prints a count per listing *and* the
  output verbatim: the count is the same before and after a restart, and only
  the STATUS column says one was `Exited (137)` and the other is `Up 2 seconds`.
  A listing with no `CONTAINER ID` header is reported as **no readable
  listing**, never as zero containers — "docker would not answer" and "there
  was nothing there" are different diagnoses.
- **A test using a `Verdict::Success` transcript will hang the suite.** Success
  enters the stage-2 loop, which sleeps 30s per poll for a window defaulting to
  ten minutes. `applied_transcript()` exists for this: a fix that ran, carrying
  both listings, whose stack did not come back — so it returns before stage 2.

#### SSM cannot reach the box: stop/start, or terminate

When the fix's `send-command` fails in **any** way — never delivered (agent
offline, `InvalidInstanceId`) or never reported back (timed out, `Failed`) —
`run_reaper_remediation` calls a `fallback` that cycles the box from the EC2
API, which needs no agent. Before this an SSM failure produced an empty
transcript, `Indeterminate`, a full stage-2 wait and an escalation, with
nothing tried in between.

- **What it does is `reaper::ssm_fallback_plan`, pure and tested**, over the
  instance's `aws:autoscaling:groupName` tag and its state. Standalone and
  running: **stop -> poll `stopped` -> 20s hold -> start**, via
  `restart_instance` — extracted from `run_power_action`, so the Inventory
  Restart and this share one copy of the poll that keeps `start-instances`
  from going out while the box is still `stopping`. Standalone and already
  stopped: just the start. **In an ASG: `terminate_instance`**, and the group
  replaces it — a stop there gets the instance marked unhealthy and replaced
  anyway, on the group's schedule. Reaper boxes are never in an ASG; the
  branch is for the fixes that come after it.
- **Membership that cannot be read refuses.** A stop on an ASG box can lose
  it, a terminate on a standalone one loses it for good; guessing either way
  is the one thing this must not do.
- **"Any failure" includes a fix that may have stopped half way** (`compose
  down` with no `up -d`). Cycling the box is still the best recovery there
  is, and the alert closing in stage 2 is still what decides success.
- **A fallback that fails escalates at once**, skipping stage 2 — nothing is
  behind the alert to wait for. One that succeeds runs stage 2 unchanged.
- **The follow-up snapshots start after the fallback**, so the +1m/+5m
  listings answer "did SSM come back after the cycle".
- **`run_ssm_fallback` refuses outside Live mode itself**, the stance
  `terminate_instance` and `request_asg_capacity` take. Phases are logged
  once each, not per 5s poll.
- **Test Alert Match reports the plan and never carries it out**: when the
  probe cannot read the box it reads the tag and state (both describes) and
  logs `a real run would fall back to the EC2 API — Restart`.

#### Off call: acknowledge after a minute, in work hours

Reaper used to acknowledge **only** on call. It now also acknowledges off
call, on narrower terms, at the maintainer's request (2026-09-29). On call is
unchanged: acknowledged at once, before the fix.

- **Off call the acknowledge is never immediate.** `run_reaper_remediation`
  calls `off_call_ack`, which is `spawn_off_call_ack`: the fix proceeds, and a
  thread of its own waits `OFF_CALL_ACK_DELAY_SECS` (60), re-reads the alert
  and acknowledges it only if `reaper::off_call_ack_due` agrees — **still
  open, nobody has acknowledged it, and Mon–Fri 08:00 up to 17:00 Chicago
  time**. The minute is the on-call engineer's to take it first; outside work
  hours the page is left to ring for whoever holds the pager, which is the old
  rule's reason and still holds there.
- **Every outcome is one log line** — acknowledged, or not and why (closed,
  already acknowledged, `outside work hours (it is Sat 10:00 Central…)`,
  could not re-read). An alert left ringing says why.
- **Duplicates get the same rule**, through the same function. A test pins
  that the duplicate arm reaches `acknowledge_alert` once (on call) and
  `spawn_off_call_ack` once (off call).
- **A refused remediation schedules nothing** — Sim, no credentials, a blank
  account. Those paths log "acknowledge withheld" and return before the ack
  point, off call as on.
- **Chicago time is hand-computed** (`us_central_dst`, `central_time`) rather
  than a timezone crate: one zone, and the US rule since 2007 — second Sunday
  of March 08:00 UTC to first Sunday of November 07:00 UTC. The day is judged
  locally, so Sunday 23:30 CST (Monday 05:30Z) is still Sunday. A change to
  the law means editing that function; the tests pin both 2026 switches.
- **Reaper only.** Pingdom and unhealthy-host still do nothing at all off
  call, and Test Alert Match still never acknowledges.
- The off-call escalation tier is unchanged: still `RE-N`, one quiet message.

#### A fix only counts if the stack stays up for two minutes

`compose ps` reading "running" straight after `up -d` proves the containers
*started*; a reaper that crashed a minute later was being reported as fixed.
`run_fix_attempts` now follows every fix with a 2-minute watch and runs the
fix at most twice:

- attempt 1 comes up and stays up for the watch -> success, on to stage 2
- attempt 1 does not come up, drops during the watch, or is never confirmed
  -> `compose down` / `up -d` again, then another watch
- attempt 2 fails any of those ways -> escalate at once (`RE-F`/`RE-N`),
  no third fix and no stage-2 wait

- **Healthy is `reaper::REQUIRED_CONTAINERS` — `cassandra-reaper` and
  `cassandra`, by exact name — and nothing else.** A healthy box also has
  `cassandra-reaper-reaper_db_init-1`, a one-shot init container that exits 0
  by design; `parse_verdict` used to demand *every* compose service be
  running, which would read that as a failed fix. `parse_verdict`,
  `stack_health` (the Override pre-check and Test Alert Match) and the watch
  all read the one list. Exact names matter: `cassandra` must never be
  satisfied by `cassandra-reaper` or by the init container.
- **The watch is nine checks, `+0s` to `+120s`, 15s apart**
  (`WATCH_SECS`, `WATCH_INTERVAL_SECS`), each its own send-command running
  `reaper_watch.sh` — it cannot live in `reaper_fix.sh`, which runs under the
  90s send-command timeout.
- **"Went down" includes a restart between two checks.** A container docker
  restarted in the 15s gap is `running` at both, so each check reports the
  start time and restart count (`docker inspect`), and `watch_check` compares
  them with the first readable check. Status alone would miss exactly the
  crash loop this exists to catch.
- **An unreadable check is skipped, except the last.** The watch passes only
  on a readable check at the 2-minute mark; a final unreadable one is
  `Unconfirmed`, which is treated as not staying up.
- **The script holds no copy of the names.** `reaper_watch_command`
  prepends `RE_WATCH_NAMES` from `REQUIRED_CONTAINERS`, the way the snapshot
  label is prepended; `the_watch_script_changes_nothing_on_the_box` also
  asserts the script names neither container. It is read-only and scanned
  like the probe — it runs up to eighteen times per remediation on production.
- **Each check logs one line** (`watch 1 +45s: cassandra-reaper running,
  cassandra running`); the `docker ps -a` it carries is logged only for the
  check that found the stack down.
- **`__RE_NODIR__` is not retried**, and **the SSM fallback is attempt 1's
  only**: a first fix that cannot be sent cycles the box and goes to stage 2
  (the watch rides on the SSM that just failed); a second that cannot be sent
  escalates.
- **The +1m/+5m snapshots start once, after the last attempt** — two sets
  would interleave in the log with nothing saying which fix each belonged to.
- `watch_reaper_stack` takes its check and its sleep as closures, so the
  schedule is tested without SSM or two minutes of real time.

#### The alert names a target group, not an instance

`match_alert` required an `i-…` and returned `None` without a word when it
found none. The real reaper alert carries `Resource ID:
targetgroup/<name>/<id>` and no instance id anywhere, so **every** reaper
alert was silently declined — the feature looked dead and the log was empty.

- **`match_alert` returns a `Subject`, not a `Target`.** `Subject::Instance`
  or `Subject::TargetGroup`, so `src/reaper.rs` stays pure — alerts in,
  decisions out, no AWS — and the one network hop lives in the GUI.
  `AlertMatch::into_target` closes the gap once the instance is known, which
  keeps `Target` meaning exactly what it always did: *we know the box*.
- **An instance id wins wherever the alert has one.** Resolving a target group
  is a network hop and one more chance to be wrong; it is the fallback, never
  the preference.
- **`find_target_group` treats `-` as a word character**, unlike
  `find_instance_id`. Target group names are full of hyphens, and stopping at
  the first one looks up a name that does not exist. It matches the bare
  resource id and the tail of a full ARN, since they are the same token.
- **The ARN is looked up, never constructed.** `describe-target-groups
  --names` then `describe-target-health --target-group-arn`. Building
  `arn:aws:elasticloadbalancing:<region>:<account>:<resource>` by hand would
  bake in the partition and an account id taken from an alert *tag*, and a
  wrong ARN does not fail loudly — it finds nothing, which reads exactly like
  an empty target group.
- **Two instance targets are refused, not arbitrated** (`sole_target_instance`).
  Nothing here can say which one the alert was about, and picking wrong runs
  `compose down` on somebody else's box. Refusing costs a remediation a human
  then does by hand — with the page still live, because nothing was
  acknowledged. An IP-type target group is refused with that as the stated
  reason.
- **Resolution happens before the cooldown check but after `already_handled`**,
  which is why `ReaperState` gained that method: an alert this process has
  already acted on must not cost two ELB calls on every 30s poll for the rest
  of the run.
- **Live mode only.** Sim fakes `auth_status: Ok`, so resolving there would
  make real ELB calls out of the mode whose promise is that it does not.
- **A resolution failure does not mark the alert handled**, so a transient AWS
  error is retried next poll. What stops the log filling is
  `report_reaper_reason_change`, which reports a reason once per alert and
  again only when it *changes* — the same pattern, and the same reasoning, as
  `poll_port_tunnels`.

#### Why the reaper feature could look dead with an empty log

Three different states all wrote nothing, and telling them apart took five
rounds of guessing. Each now says so:

- **The gate.** `reaper_enabled_for` false was a bare `else { None }`. Startup
  now logs `reaper: off — reaper.enabled is false in this build` or
  `reaper: off — os_user 'x' is not on reaper.allowed_users`, and `reaper=` is
  on the `gates:` line beside `alerts=`.
- **Armed and idle.** A poll that matches nothing wrote nothing, so a running
  thread and a thread that never started were indistinguishable. There is now
  a DEBUG heartbeat per poll: `reaper: polled 10 alert(s), 0 matched`.
- **Identified but unusable.** `identifies` is split out of `match_alert` so
  the caller can tell "not a reaper alert" from "a reaper alert naming nothing
  actionable". The second is a WARN naming the alert id. That is the case
  above, and it must never be silent again.

#### The reaper stack lives at `/opt/cassandra-reaper`

`reaper::REAPER_DIR`, named once and used by both scripts and by every
message either this module or the GUI produces about them. It was `/opt/reaper`
in all four, which is a failure that hides itself completely: the guard trips,
the script reports `__RE_NODIR__`, and both a real remediation and the probe
say "not one of our boxes" — indistinguishable from the truth.
`the_scripts_and_the_parser_name_one_reaper_directory` checks both scripts use
the constant *and* that neither still says `/opt/reaper`, which is
substring-safe since `/opt/cassandra-reaper` does not contain it, so a
half-applied rename fails.

#### The poll always reads the alert in full

`fetch_latest` (the list) **omits `description`**, and these alerts name their
target group *only* there:

```
Resource ID: targetgroup/<name>/<id>
```

So the poll declined every reaper alert while Test Alert Match — which reads
`/alerts/{id}` — resolved the same alert id fine. Same matcher, different
payload. `Alert::description` warns about this in its own doc comment.

Every alert the poll might act on is now read in full by id
(`fetch_alert_in_full`), never matched off the list. Matching the list first
and falling back would work, but these alerts are shaped the same every time,
so a fallback that fires on every single alert is a slower way of always
fetching with a second path to keep correct.

**The three checks the list *can* answer run first** — identified, closed,
already handled — so a settled alert never costs a call. A failed read leaves
the alert unhandled, so the next poll tries again.

#### Duplicate alerts: the first one owns the incident

Two reaper alerts a minute apart are one outage. The first starts the fix and
carries the escalation; every later alert for the same thing is
**acknowledged and otherwise ignored**.

- **The suppression used to skip the acknowledge too.** The cooldown check sat
  above it, so a duplicate was dropped without being acked and kept ringing —
  observed as two alerts a minute apart where only the first was
  acknowledged. The on-call lookup now happens **before** the decision,
  because the duplicate branch needs it.
- **The key is `(fix, instance)`, not the instance** (`ReaperState::incident_key`).
  Keyed on the box alone, the first script's run would silence a second
  script's alerts on the same box — which is why `FixKind` is a value on
  `AlertMatch`/`Target` rather than being left implied. There is one variant
  today; the point is that adding the second does not require finding this
  code again.
- **`ActDecision` replaces a bool**, because "do not act" now has two
  meanings that must not share a branch: `AlreadyHandled` (this exact alert,
  already acted on and already acked — do nothing) and `Duplicate` (another
  report of a live incident — **acknowledge**, run nothing).
- **Off call a duplicate gets the delayed, work-hours-only acknowledge** the
  owning alert gets — see "Off call: acknowledge after a minute, in work
  hours" below.
- **`mark_duplicate` deliberately does not touch the incident.** It adds the
  alert to `handled` so it is never reconsidered, and leaves the owner and the
  timestamp alone. Refreshing them would let a steady trickle of duplicates
  extend the suppression indefinitely and never re-run the fix for an outage
  that is genuinely still going.
- **The escalation is unchanged and belongs to the first alert.** Duplicates
  emit no `Outcome`, so they cannot start a second stage-2 watch or page twice
  for one outage. If reaper is still down, the first alert's remediation
  escalates exactly as it would have.
- **The window is `cooldown_mins`, now defaulting to 2.** It already meant
  "minimum gap between two remediations of the same thing"; re-keying it is
  what makes that sentence true. Two alerts a minute apart are one outage; a
  fresh one several minutes later is a fresh problem and gets a fresh fix.

#### Run Remediation, Re-run Alert Check, and Override

Two buttons beside Test Alert Match, same `reaper.allowed_users` gate.

**A reaper alert's title must contain "reaper"** (`reaper::REAPER_TITLE_WORD`,
case-insensitive, checked first in `reaper::identifies`). The three `*_contains`
rules are ORed, so one broad rule used to claim other apps' alarms (an
`UnHealthyHostCount` message, a shared App tag) and `compose down` ran against
them. The title word is a hard AND in code, not a config value, so no rule can
widen it. Everything that asks "is this reaper's" goes through `identifies`
(`match_alert`, `unhealthy_host::claims`, `dry_run_route`, the manual route), so
an alert without it falls through to unhealthy host / instance age / pingdom.

**Run Remediation routes by alert type** (`start_manual_remediation`, using
`dry_run_route` — the same precedence as Test Alert Match, so the two cannot
disagree about which watcher owns an alert). It used to run the reaper fix for
everything and only refused what reaper's rules missed, so an unhealthy-host
alert was either declined or, with a broad reaper rule, got `compose down`.

- **Reaper** — `start_reaper_remediation`, unchanged (Override applies here only).
- **Unhealthy host** (`run_unhealthy_host_remediation`) — `uh::plan` and the
  ASG-tag guard applied now, with no 7-minute ack wait: on call it acknowledges
  first, off call it does not. Then the watcher's own wait
  (`after_terminate`, or `vault_retry` and re-plan for Vault) and an `RE-F`
  escalation if the alert is still open. If nothing is terminated on the first
  pass it stops and reports why, with no wait and no email.
- **Instance age** (`run_instance_age_remediation`) — one pass of `ia::decide`.
  Only `Terminate` acts (acknowledging first when on call); `Wait`/`Refuse`
  change nothing and say why. No follow-up escalation, as the watcher has none.
- **Pingdom / unclaimed** — refused with a sentence; nothing runs.
- **The terminating routes need their own list.** The button sits behind
  `reaper.allowed_users`; `manual_remediation_refusal` also requires the user to
  pass `unhealthy_host.is_allowed_user` / `instance_age.is_allowed_user`
  (enabled + named), so being on the reaper list alone cannot terminate.
- Unhealthy-host and instance-age lines go to their own log sources; the route
  decision goes to Alert Test.

**Run Remediation** treats the alert as if it had just arrived, whatever state
it is in — open, closed, acknowledged or not — and ignores the cooldown and
whatever this session has already handled, because a person asking for it has
overruled both.

- **A closed alert is a caller's choice, not a constant.**
  `run_reaper_remediation`'s last look aborts on a closed alert, which is right
  for the poll (a sixty-second self-close is real on this feed) and wrong for a
  button. It takes a `ClosedAlert` — an enum, not a second `bool`, because it
  sits next to `on_call` at every call site and two adjacent booleans swap
  silently.
- **Always enabled once an alert id is typed.** It used to be disabled under
  `reaper.dry_run`; that field no longer exists.
- **The confirmation names the alert, lists the two commands, and says that
  being on call means acknowledging first.**
  It cannot name the instance: resolution is two AWS calls away and happens
  after the click. It says so, and points at Test Alert Match.

**Override** (beside it) skips the health pre-check.

- **Unticked, the box is read before it is touched** — the same read-only probe
  script — and the fix is skipped when the stack is already up. An alert stays
  open long after the box behind it recovers, so the alert cannot answer "does
  this still need fixing"; only the box can.
- **The rule is `stack_health`:** a compose service not running outranks any
  uptime; otherwise the *youngest* container decides, since one container
  looping is enough to make the stack unwell. At or under
  `RESTART_WINDOW_SECS` (60) it is treated as stuck restarting and fixed; above
  it the run stops and reports `currently up and running (cassandra-reaper up
  8m, cassandra up 1d 9h)`.
- **The boundary is inclusive on purpose.** The two errors are not symmetric:
  calling a looping stack healthy leaves an outage in place, while calling a
  just-recovered stack broken costs one more restart of something that was
  already restarting.
- **`Unknown` is never read as healthy.** A transcript that did not say gets
  the fix, saying which it was — the person asked for the run, and refusing on
  evidence we do not have is the worse call.
- **Uptimes are computed on the box, not parsed from `docker ps`.** That column
  is prose — `Up 8 minutes`, `Up 33 hours (healthy)`, and `Up About a minute`,
  which sits exactly on the boundary this decides. `reaper_probe.sh` emits
  `__RE_UPTIME__ <name> <seconds>` from `docker inspect .State.StartedAt`
  against the box's own clock. Still read-only.
- The tick is captured **when the button is pressed**, not read at confirm
  time, so toggling it while the dialog is open cannot change what was agreed
  to. The dialog restates which mode it will run in.

**Re-run Alert Check is gone**, along with the condvar nudge behind it. It read
as "check the alerts again" and actually meant "forget every handled alert and
every cooldown, then act on whatever is still open" — so the one button whose
name promised the least was the one that could start a real `compose down`. The
row menu and the Alert ID box aim at a specific alert, which is what anyone
re-running something actually wants. The poll thread sleeps its interval again.

**One alert cannot be remediated twice at once.** The poll and the button each
spawn their own thread, so `ReaperState` cannot arbitrate between them —
it is owned by the poll. `ReaperInFlight` is a shared set of alert ids with a
`Drop` guard, claimed *before* the spawn for the same reason `mark_handled` is.
Without it a press and the next poll can put two `compose down`/`up -d` on one
box at once.

#### Test Alert Match (Alerts window)

An alert id in, the whole decision out, without taking anything down to see
it: fetch the alert, run `identifies` / `match_alert`, resolve the subject,
**read the box itself**, report the projection. Results land in the log under
On-Call → Reaper Down.

Named for the alert, not for reaper — the matcher is reaper's today and more
are expected. The log lines still say `reaper probe:`, which is accurate about
what actually ran.

`reaper_probe.sh` is `reaper_fix.sh` with every command that *changes*
something removed: the `/opt/cassandra-reaper` guard, `docker ps -a`, `systemctl
is-active reaper-watchdog`, `docker compose ps --format json`. Same markers,
so one parser reads both.

- **That it changes nothing is a test, not a review note.**
  `the_probe_script_changes_nothing_on_the_box` scans the executable lines for
  every mutating verb and for any redirection. This is pointed at production
  from a button labelled "test"; a mutating line added later would run
  unannounced. The scan skips comments deliberately — the file's header names
  the commands it must never run, and that sentence is worth keeping.
- **The container listing runs *before* the directory guard**, in both the
  probe and the fix. The guard exists to stop the fix *changing* anything on a
  box that is not ours; a listing changes nothing, and the moment the guard
  trips is exactly when someone needs to know what is running there. Found the
  hard way: a real box with three containers reported a bare `__RE_NODIR__`
  and nothing else. `both_scripts_list_the_containers_before_the_directory_guard`
  pins the new order and `the_fix_still_checks_the_directory_before_it_changes_anything`
  pins the half that is load-bearing — the compose commands stay behind
  the guard.
- **`systemctl is-active`, never `status`.** It reports and nothing else. The
  fix no longer touches the watchdog, so inactive means something else stopped
  it (older fix runs left it stopped).
- **The state summary is `compose_services`, not `parse_verdict`.** The verdict
  answers "did the fix work" and words its failure as `not running after
  restart` — a restart the probe never performed, and a sentence in the log
  describing something that did not happen. `compose_services` also *skips* an
  unreadable line rather than degrading to `Indeterminate`: nothing acts on
  this, it is one line for a human, and the transcript is logged verbatim
  beside it.
- **`reaper_account_context` is shared** with `resolve_reaper_target`, so the
  Live-mode, blank-account, credentials and auth checks happen in one order in
  one place. The probe builds the context itself because it needs it twice —
  to resolve the target group, then to send the read-only command to whatever
  that resolved to.
- **A box that cannot be read is a warning, not an abort.** The projection
  below it is still worth reporting, and "the box could not be reached" is
  itself an answer about whether a remediation would get anywhere.

- **It never acknowledges and never changes anything on the box** — but it
  *does* send one read-only SSM command, and it *does* reach the notifier.
  See "Test Alert Match is the dry run, and it really does page" below; the
  read-only guarantee rests on `reaper_probe.sh`, not on the caller. The read-only ELB calls behind a target group
  are the only thing it touches in AWS.
- **Gated on `reaper.allowed_users` without `reaper.enabled`.** Gating it on
  the feature being armed would withhold the tool from the only situation it
  exists for — getting the rules right *before* arming.
- **Its own channel** (`reaper_probe_tx/rx`), because `ReaperRuntime`'s exists
  only when the feature is armed. `poll_reaper_events` drains both.
- A closed alert is reported and the projection continues, since a probe run
  after the fact is the normal case.

### Pingdom: acknowledge, wait ten minutes, escalate

`src/pingdom.rs` is the second alert watcher on the same JSM feed. It does
three things and only three: **acknowledge** a pingdom alert as soon as it is
seen, **wait** for it to close, and **escalate** if it is still open
`watch_mins` (10) later. There is no remediation, and nothing here ever
touches an instance — which is why it is its own module rather than a second
`FixKind` in `reaper.rs`.

- **Off call it does nothing at all** — no acknowledge, no timer, no
  escalation. This is the opposite trade to reaper's, where off call still
  sends one quiet message. Pingdom is only looked at by whoever holds the
  pager, so acting off call would silence somebody else's page *and* ring a
  phone about an alert this machine has no business taking. A lookup that
  **failed** counts as off call: it is the only direction that can do neither
  by mistake. `pingdom_on_call_decision` is pure and separate from the loop so
  that rule is pinned by a test rather than by reading a `continue`.
- **The environment comes from the alert summary, not the `Environment:`
  tag.** These alerts do not carry that tag, so `environment_from_title` reads
  `Alert.message`. That field *is* in the list payload — unlike `description`,
  which is what forces reaper to `fetch_alert_in_full` — so pingdom matches
  straight off `fetch_latest` and never reads an alert in full to decide.
- **`pingdom.environment_after` is the rule that matters: a list of app names,
  and the environment is EVERYTHING AFTER the first one that appears.** List
  order decides, not the summary's word order, and markers match
  case-insensitively (an app name drifts in case the same way `MMODAL_ENV`
  does). A blank entry is skipped — it would match at offset 0 and make the
  whole summary the environment.
- **Everything after, not the next word, because an environment can be two
  words** (`prod one`). Taking one word would file `prod one` and `dev one`
  under the same `one`, which is the wrong incident. The cost is that trailing
  prose after the environment ends up in the key — visible in the log line, so
  the marker gets moved.
- **The fallback is the last word**, which is what this did before markers
  existed. It cannot see a two-word environment, so the log says
  `last word of the summary` when it fires — that is the signal to add a
  marker. `IncidentKey` normalises **case and internal whitespace**, so
  `prod one`, `PROD ONE` and `prod  one` are one environment.
- **Every first sighting logs what the summary yielded and by which rule**
  (`EnvSource::describe`), and the dry run logs it along with the configured
  markers. Without that line an environment read wrongly is invisible until
  two unrelated outages share a timer.
- **A token carrying `{`, `}`, `%`, `<` or `>` is refused.** This feed has been
  observed serving unrendered `{{…}}` and `&{%…%}%` where values should be; a
  live pull found two of ten alerts with a templated `App:` tag. Keying an
  incident on a template string would file unrelated outages under one
  environment and suppress all but the first.
- **CHANGED (2026-12-16): every alert is its own incident.** `PingdomState::consider`
  keys the watch on the alert id, so each pingdom alert is acknowledged, timed
  for `watch_mins` and escalated on its own; `Action::AckOnly` is no longer
  produced. The environment is still read, but only to name the incident in the
  log. The bullets below about environment-keyed duplicates, slot-holding and
  "only the owner's close" describe the old rule and are history.
- **Duplicates are keyed on environment** (`IncidentKey`), upper-cased —
  `MMODAL_ENV` is free text, and the repo already has the scar of treating
  `dev1` and `DEV1` as two things. Several checks failing in one environment
  are one outage: the first alert owns the timer and the escalation, every
  later one is **acknowledged and otherwise ignored**. A different environment
  is a new incident with its own timer, so PROD escalating never suppresses a
  DEV1 outage.
- **A duplicate deliberately does not refresh the owner's deadline.** Same
  reasoning as reaper's `mark_duplicate`: a steady trickle would otherwise
  hold the escalation off indefinitely, which is exactly when it is needed.
- **An alert whose environment cannot be read becomes its own incident**,
  keyed on its alert id. That can page twice for one outage; grouping them
  under a blank key would swallow a second one, and swallowing is the worse
  error.
- **The environment's slot clears only when its alert closes** — there is no
  ceiling. One alert nobody closes therefore mutes that environment until the
  app restarts. Chosen deliberately: never paging twice for one incident was
  worth more than the stuck-open case, and per-environment keying already
  bounds the blast radius to one environment.
- **Only the *owner's* close ends an incident.** A duplicate resolving on its
  own says nothing about the outage the timer is about
  (`a_duplicate_closing_does_not_end_the_incident`).
- **Owners are re-read by id every poll**, never inferred from the list: an
  alert older than `fetch_count` has fallen off it, and its absence there is
  not evidence that it closed. A failed re-read leaves the incident alone — it
  must not both free the slot and cancel the escalation.
- **A failed acknowledge does not drop the watch.** It costs a duplicate page;
  dropping the timer costs the escalation.
- `PingdomState` is owned by the poll thread and never shared, so there is no
  lock anywhere — the same property `start_reaper_poll` keeps. Nothing here
  blocks longer than one HTTP call, so unlike reaper there is no per-incident
  thread; the only work handed off is the send.

#### SUPERSEDED (2026-11-17): escalation is now "assign the alert to me"

Every watcher's escalation (reaper, pingdom, unhealthy host, instance age,
Grafana, disk utilization, custom alerts, and the manual Run Remediation
paths) no longer sends email. `escalate_by_assigning` calls
`alerts::assign_if_open`: it re-reads the alert and, only if it is still open,
`POST`s `/alerts/{id}/assign` with `{"owner":{"id":"<MY_ID>"}}`. A closed
alert is left alone, as before. `send_escalation.ps1`, its marker parser and
the Outlook plumbing are deleted. Consequences worth knowing:

- **The gate is now `MY_ID`** (env or Credential Manager), not the escalation
  mailbox: with no account id the escalating watchers stay dark and say so.
- **Test Alert Match just assigns the alert to you**, whatever its state. It no
  longer routes to a watcher or probes any box.
- **The assign endpoint is assumed** (Opsgenie-compatible), not yet verified
  against the live tenant. A wrong endpoint surfaces as a failed escalation
  in the log.
- Still in the lib but unused by the GUI: `reaper::escalation_subject`,
  `jsm_auth::escalation_mailbox`. The sections below describing the email
  (subject carries only a code, Outlook COM, EDR constraints) are history.

#### The escalation send — the app's first working outbound path

Until this landed **nothing in the app sent anything**: `ReaperEvent::Outcome`
pushed into `pending_notify` and no code drained it, exactly as
`2026-08-19-oncall-test-send-design.md` records. `send_escalation_email` is
that missing half.

- **The subject is the entire payload and the body is empty.** No domain, no
  environment, no account, no alert text. The environment is used *locally* to
  key incidents and never leaves — `a_pingdom_escalation_carries_nothing_but_a_code_and_a_time`
  asserts the incident label and the alert id are both absent.
- **The code is `RE-F`, reused from reaper rather than minted new**, and taken
  from `OutcomeCode::Failure.as_str()`, never written as a literal. The
  Pi-side daemon tiers on that vocabulary; a code it does not recognise is
  escalated as unknown, which is a failure that looks exactly like success
  from this side. Reusing it also means no Pi-side change was needed.
- **It must never route through `send_access_email.ps1`.** That script's
  recipient gates exist because it attaches a private key, and they must not
  be relaxed to fit a fixed configured address with no attachment.
- **Two EDR constraints carry over from the access-email spawn**: the script
  is run from the file **next to the exe**, never written to `%TEMP%`, and
  `-WindowStyle Hidden` is not used — the console is suppressed with
  `CREATE_NO_WINDOW`, an ordinary Win32 flag. `package_windows_zip` already
  copies `send_escalation.ps1` beside the exe.
- **No marker is read as failure, never as success.** The script prints
  exactly one marker on every path, so silence means it did not run.
- **A send that fails is never retried**, and is logged at **error** saying the
  alert is acknowledged and nothing will ring. Retrying risks double-paging,
  and the parent design's most important property is one email per failure and
  never a repeat — a re-send would defeat the Pi-side acknowledgement, which is
  the one thing that must not travel back across the boundary.
- **`escalation_script_args` names `-To`/`-Subject` once**, shared by the spawn
  and by the test that checks the script declares them. They live in different
  files, a rename is not a compile error, and PowerShell would reject the call
  at runtime inside a spawn nobody is watching — the same drift that broke
  `secondary_mirror_step_matches_its_wait`.

#### Why the pingdom watcher could look dead

Four states leave it dark and each one names itself at startup
(`pingdom_gate_report`, pure and tested), plus `pingdom=` on the `gates:` line:

- `pingdom.enabled` is false in this build
- the os_user is not on `pingdom.allowed_users` (`"*"` is **not** honoured
  here, as it is not for reaper)
- no JSM credentials
- **no escalation mailbox** — `ESCALATION_MAILBOX`, or the
  `ec2_manager/escalation_mailbox` credential. It stays dark rather than
  running acknowledge-only, because silencing a live page and then never being
  able to ring is worse than doing nothing.

The address itself never appears in a startup line: the app log gets pasted
into tickets. Armed, there is a DEBUG heartbeat per poll
(`polled N alert(s), M matched, K incident(s) being timed`) so a running
thread and a thread that never started are distinguishable.

`dry_run` is **not** a config field for either watcher — see "Test Alert
Match is the dry run, and it really does page" below.

### Unhealthy host: acknowledge, terminate, escalate

`src/unhealthy_host.rs` is the third watcher on the same JSM feed, for the
application `UnHealthyHostCount` alarms. **On call only**, like pingdom:
acknowledge, wait `ack_wait_mins` (7), read the target group and terminate
one unhealthy instance so the ASG replaces it, wait `after_terminate_mins`
(10), escalate with the same `RE-F` email if the alert is still open. The
state machine is pure; the GUI thread (`start_unhealthy_host_poll`) makes
every call.

- **`title_app_names` is required, and it is the only rule that narrows.**
  The three `*_contains` rules are ORed with each other, so each one filled
  in *widens* what is claimed — which meant the shipped
  `message_contains: "UnHealthyHostCount"` claimed every such alert on the
  feed, for every app, with no way to say "only mine". `identifies` is now
  `matches_metric_rule(...) && names_an_app(...)`: the first half says *is
  this an UnHealthyHostCount alert*, the second says *is it one of ours*.
  - **It reads the alert TITLE (`message`), not the `App:` tag.** These
    alarms carry the app in the title
    (`[Target Group]: prod-cassandra-UnHealthyHostCount-Critical`), and the
    tag is the field this feed has been observed serving as an unrendered
    `{{…}}` template. `app_contains` still reads the tag, which is why the
    new field is *not* called `app_names` — two adjacent `app_*` fields
    reading different sources is how somebody fills in the wrong one.
  - **Empty keeps the watcher dark**, as a fifth state in
    `unhealthy_host_gate_report`, checked after `allowed_users` and before
    the JSM credentials. The matcher already fails closed on an empty list;
    the gate is what makes it *say so* rather than look dead — the lesson
    the reaper section records three times over.
  - **A blank entry names nobody**, in the matcher (`contains_ci` refuses a
    blank needle) and in the gate (`names_any_app` skips blanks). An empty
    string is a substring of everything, so one stray `""` would silently
    restore "act on every app on the feed" — the same trap as a blank
    forwards section marker.
  - **A name is a substring, so `"cassandra"` also matches a
    `cassandra-reaper` title.** The list is therefore a second route by
    which reaper's own alarm reaches this watcher, and the reaper block's
    own rules — which ship blank, matching nothing — are what stop it.
    `reaper_still_wins_over_a_listed_app` pins that.
- **2026-10-27: an ASG instance gets an instance refresh, not a terminate.**
  `refresh_asg_instance` reads the chosen unhealthy instance's
  `aws:autoscaling:groupName` tag (same refusal rules as before) and calls
  `start_instance_refresh` — the one `start-instance-refresh` call site, Live
  only, 100% min / 110% max healthy (`REFRESH_PREFERENCES`) so a replacement is
  up before anything old is terminated. **It refreshes the whole group**, not
  one instance: intended, since one unhealthy member usually means another is
  about to be. Consequences: the per-incident budget and the Vault 7-minute
  re-plan no longer apply on this path (one refresh, one wait).
  - **`after_refresh_mins` (20) is measured from the ACKNOWLEDGE**, not the
    refresh call (`Incident.acked_ms`, `Wait::AfterRefresh`); never earlier
    than now. It is used whenever a refresh was attempted, success or failure;
    a refused one (no ASG tag) keeps the old `after_terminate` wait.
  - A failed refresh, or `InstanceRefreshInProgress`, is logged and **not
    retried**; the alert keeps timing to the same deadline.
  - **Flashing yellow toolbar line** `<target group> refreshing`
    (`unhealthy_host_refreshing`, keyed on the owning alert id), not
    clearable; removed when the incident closes or escalates.
  - Test Alert Match's unhealthy-host route still reports a terminate plan and
    was not updated. `MinHealthy/MaxHealthy` 100/110 is unverified against a
    live group (esp. desired=1, and an already-unhealthy member).
- **Reaper wins.** The reaper alarm *is* an `UnHealthyHostCount` alarm, so
  `claims` refuses any alert `reaper::identifies` — whether or not reaper is
  armed. Reaper's fix must never be replaced by a terminate.
- **Off call no incident starts; one already running finishes.** It was
  acknowledged by this machine, so the real page is silent, and dropping it
  at a rotation boundary leaves an acknowledged alert nobody is timing.
- **Insurance: the second alert for a target group inside
  `insurance_window_mins` (60) is not acknowledged and nothing is done.** The
  log gets an error line and the Connections toolbar a red banner reading
  `<alert title> x2` (`unhealthy_host_notice`, cleared with the ✖). The
  window slides. After the hour with the first incident still unresolved the
  slot is held (`Action::SlotHeld`): still no acknowledge, no notification.
- **Only an instance reported `unhealthy` is ever terminated**, the lowest id
  where several are, and the budget is one for an ordinary group and two for
  Vault — both pinned by tests over `plan`. A draining, initial or IP target
  is never named.
- **Only an ASG-managed instance is ever terminated.** Before the terminate
  call, the poll thread reads the chosen instance's
  `aws:autoscaling:groupName` tag (`instance_asg_group`, one
  `describe-instances` through `aws_json`; the pure parse is
  `unhealthy_host::parse_asg_group`, tested without AWS). No tag, or a
  failed read, refuses the terminate outright — logged at Error, naming the
  instance — and the alert keeps timing toward its ordinary escalation
  deadline unchanged. The entire justification for terminating is that an
  ASG replaces the instance; a target group can just as well hold
  standalone instances — hand-built, Terraform-managed, a migration
  leftover — and terminating one of those loses capacity permanently with
  nothing to replace it. Every other failure mode in this feature is
  recoverable; this one is not.
- **Vault is one rule applied at every check**: a healthy instance exists,
  so terminate the unhealthy one and wait the long window; none does, so
  terminate one, wait `vault_retry_mins` (7), and check again. A Vault group
  not holding exactly two instances is left alone.
- **The unexpected shape terminates nothing and keeps the deadline.** No
  unhealthy member, an unreadable group, a terminate that fails: logged, and
  the alert is timed to the same deadline. A failed terminate spends none of
  the budget and is never retried.
- **The re-read right before `due()` is also, in the ordinary case, the last
  look before a terminate.** Every watched alert is re-read by id each poll
  (closing the incident if it has cleared) immediately ahead of
  `state.due(...)`, which is what can hand back a `Phase::Check`. If the
  alert closes in the gap between that successful re-read and this same
  poll's check — **and** this poll's re-read for that owner then fails — an
  instance is terminated for an incident that is already over. The failed
  read is logged (`could not re-read {id}, still timing it: …`); the window
  this can happen in is roughly one poll wide. Reaper documents the same
  trade for its own last look, immediately before its first mutating
  command.
- **`terminate-instances` has exactly one call site** (`terminate_instance`),
  pinned by `terminate_instances_has_exactly_one_call_site` in the shape of
  the `reboot-instances` scan. The id is whitelisted with `find_instance_id`.
  The function also refuses outside Live mode itself, rather than trusting
  its one caller (`reaper_account_context`) to have kept it there — the
  same stance `request_asg_capacity` takes for the other destructive write
  in this app, so the function is safe standing alone.
- **The target group is read the way reaper reads it** —
  `reaper::alert_target_group`, extracted from `match_alert` — and every
  candidate alert is read in full by id, because the list omits
  `description` and that is the only place these alarms name the group.
- **Nothing new crosses the org boundary.** The subject is
  `escalation_subject(Failure, created_at)`; the title, count, target group
  and instance ids stay local.
- Gates: `unhealthy_host.enabled` plus `allowed_users` (`"*"` not honoured),
  a non-empty `title_app_names`, JSM credentials, and the escalation mailbox. `unhealthy_host_gate_report`
  names each dark state at startup and `unhealthy_host=` is on the `gates:`
  line. Its log source has an **Unhealthy Host** entry in the Logs tab's
  On-Call dropdown, and Test Alert Match routes to it (after reaper, before
  pingdom), reading the group and reporting what would be terminated.

#### Right-click an alert row

Every cell in the Alerts window's grid carries the same context menu
(`alert_row_menu`): **Test Alert Match** and **Run Remediation**, aimed at that
row. Copying an id out of the table and into a box to act on it was a step that
existed only because the box came first.

- **Every cell, not the row.** egui's `Grid` has no row-level response, so
  without this the target would be whichever column the user happened to aim
  at.
- **It writes into the caller's `Option`s rather than acting.** The menu is
  drawn deep inside a closure with `&self` borrowed; the results are applied
  after the window renders, exactly as the buttons' already are. That is also
  what keeps the two entry points from drifting — they converge on one pair of
  variables.
- **Same gate as the buttons** (`reaper_probe_enabled`, i.e.
  `reaper.allowed_users`), read into a local before the grid closure for the
  same borrow reason.
- Dry run runs at once; Run Remediation goes through its confirmation carrying
  the Override tick as it stands.

#### A closed alert is said once, not every poll

`reaper::alert_is_closed` and `already_handled` used to send a `Skipped` event
per alert **per poll**. A closed alert stays on the `fetch_latest` window until
newer alerts push it off, so a single settled alert wrote a line every 30
seconds — DEBUG, so usually invisible, but real, and it counted against
`MAX_LOG_LINES`. Both now go through `report_reaper_reason_change`, which
reports once per alert and again only if the reason changes. A closed alert is
finished, and the log says so once.

Pingdom never had the problem: its closed check `continue`s silently, and a
watched alert that closes logs one line and drops the watch, so it stops being
re-read at all.

#### Test Alert Match is the dry run, and it really does page

`dry_run` used to be a `features.json` field on `reaper` (and briefly on
`pingdom`) meaning "log what you would do and touch nothing". It is gone from
both, and there is no checkbox in its place. **Test Alert Match is the dry
run.** Run Remediation and Override are unchanged.

- **It sends a real escalation.** That is the point: a simulated send leaves
  the only part that can silently be broken untested. The button's hover text
  leads with it, because a control called "Test" that rings a phone is
  otherwise a trap.
- **It does everything except the thing that changes something.** For a reaper
  alert: fetch, identify, match, resolve the target group to an instance, and
  read the box with `reaper_probe.sh` — `docker ps -a`, `compose ps`, the
  watchdog, container uptimes — then escalate as though the fix had failed. No
  `compose down`, no `compose up -d`. For a pingdom alert:
  fetch and identify, which is all a pingdom decision has ever needed, then
  escalate. No ten-minute wait.
- **It never acknowledges**, either watcher. Acking silences a live page, and
  doing that as a side effect of a test is not a test.
- **On call is reported but not obeyed.** The log says what a real run would
  have done about acknowledging; the escalation goes either way, since it
  lands in the operator's own mailbox and is the thing being tested.
  Withholding it off call would make the feature untestable exactly when
  someone is setting it up.
- **`dry_run_route` decides which watcher runs, and reaper wins when both
  claim the alert** — it is the one with a box to read, so the more thorough
  run happens and answers the pingdom question on the way. Pure, so the
  precedence is pinned by a test rather than by the order of two `if`s inside
  a thread. Blank `*_contains` rules claim nothing, so an unconfigured build
  routes everything to `Neither`.
- **An alert no watcher claims escalates nothing** and says so. Paging about
  an alert neither watcher would ever act on proves nothing about either.
- **Its output is its own log source, `LogSource::AlertTest`**, with its own
  **Alert Test** entry in the Logs tab's On-Call dropdown — not the claiming
  watcher's. A dry run is one thing a person just asked for and wants to read
  end to end, and a *pingdom* run filed under Reaper Down (which is what
  happened before this existed) is invisible to the filter they would tick.
  The run is bracketed by `===== START` / `===== END` lines at warn level, so
  it is findable in an unfiltered log too. The reaper transcript is rendered
  inline into the same source rather than sent as `ReaperEvent::Transcript`,
  or that one part of the run would file itself as reaper output.
- **The hover text must stay watcher-neutral.** Which watcher claims the
  alert is not known until it has been fetched, so a tooltip promising
  `compose down` is simply wrong on a pingdom alert — it said exactly that
  until a user hovered one. It now names what each watcher does.
- **Run Remediation routes by alert type, and its hover is watcher-neutral**
  (`RUN_REMEDIATION_HOVER`, shared by the button and the row menu): it names
  what each route does, disk utilization included, as the Test Alert Match
  hover does. It used to open with "Reaper alerts only ... compose down",
  which was wrong for every other route. The confirmation dialog lists the
  disk-utilization route too. The row menu offers it on every alert because
  the menu is drawn before anything is fetched; on a pingdom alert there is
  no fix to run and the log says so.
- **A failure the person needs to see goes to the window, not just the log**
  (`alert_submit_error`, a red line under the Alert ID box): an alert id that
  could not be fetched, one no watcher claims, or a send that did not go. The
  log is a different tab, and "nothing happened" is what a wrong id otherwise
  looks like. It clears on the next submit, and goes through `note_label` like
  every other status-coloured line — a bare `colored_label` stays thin on a
  light panel, and there is a test that says so.
- **No confirmation dialog.** Nothing is taken down, and the mode is meant to
  run the moment it is asked to. Run Remediation keeps its confirmation.
- **`start_reaper_probe` is gone**, folded into `start_alert_dry_run`. Keeping
  both would have been two overlapping walks of the same alert, one of which
  escalated and one of which did not.

**The cost of removing the field:** reaper drops from three safeties to two.
`enabled: true` plus a name on `allowed_users` now arms a live
`compose down`/`up -d`; there is no longer a third flag standing between a
config edit and production. Both remaining gates still ship closed, and every
`*_contains` rule ships blank, which matches nothing.

#### The Logs tab's On-Call filter

Right of the **Jira Alerts** checkbox, an **On-Call** dropdown with one
checkbox per on-call script (today: **Reaper Down**). Ticking one narrows the
log to that script's lines; nothing ticked is the whole log, exactly as before.

- **`LogEntry.source` is what it filters on**, not a substring scan of the
  message. Only the on-call scripts are distinguished — `LogSource` is not a
  general-purpose subsystem tag.
- **Nothing ticked must stay "everything".** A dropdown nobody opens must not
  remove anything from view, so `OnCallFilters::includes` returns `true` for
  every source when the selection is empty rather than matching nothing.
- **The closed button says when it is filtering** (`On-Call: Reaper Down`).
  The popup shuts as soon as it is used, and without this the only evidence
  that most of the log is hidden is the log being short — which reads as the
  app having stopped logging.
- **The level checkboxes still apply**, ANDed with the selection: both filters
  are on screen and independent, and one predicate feeds the count line, the
  view and Copy All.
- **The Jira Alerts trace is not affected by the selection.** An alerts call
  and the remediation it triggered are the same story; hiding one while reading
  the other is the opposite of what the dropdown is for.
- Gated by `alerts_enabled`, the same gate as the checkbox beside it.

#### Who the app thinks you are

`features::current_os_user` is the single string every `allowed_users` gate
compares against, so whatever can set it can arm every feature those lists
guard. It **asks the operating system** — `GetUserNameW` on Windows, the
effective uid from `/proc/self/status` resolved through `/etc/passwd` on Linux
— and never reads `%USERNAME%` / `$USER`.

- **It used to read the environment**, which any user can set for one launch:
  `set USERNAME=someone-on-the-list` armed the watchers, the Jira button and
  the remediation controls, and the `gates:` line then reported the spoofed
  name as though it were a fact. `the_username_does_not_come_from_the_environment`
  sets both variables and asserts the answer does not move. It is deliberately
  **one** test — `set_var` is process-wide, and split up the cases would race
  under the parallel runner.
- **A name that cannot be determined is empty, and empty is on no list** —
  `user_in_list` and `names_user` both refuse it, wildcard included. Failure
  closes every gate rather than opening one, and the `gates:` line prints
  `(unknown!)`, which is the signal to look here.
- Linux is the development build (this ships on Windows), but it resolves the
  same way: a rule proved on one platform and not the other is not a rule.

#### You only see the on-call output you are on the list for

`LogVisibility` is what a user is *entitled* to read; `OnCallFilters` is what
they have *chosen* to narrow to. A user off a watcher's `allowed_users` never
sees that watcher's lines — filtered or not — its row is not drawn, and with
no watcher naming them the whole dropdown is gone rather than drawn empty.

- **It ANDs into the one predicate**, ahead of the selection and the level
  checkboxes, so the view, the count line and Copy All cannot disagree about
  what is readable. The count's denominator is the *permitted* total, not
  every line held: counting the hidden ones would report how much is hidden.
- **Keyed on list membership, never on `enabled`.** A listed user with the
  feature switched off still sees the startup line saying it is switched off.
  That line is the whole diagnosis when a watcher looks dead — reaper had
  three dark states that each wrote nothing and telling them apart took five
  rounds of guessing — so hiding it from the person the feature belongs to is
  exactly backwards. `is_listed_user` answers "is this one of the people this
  is for"; each watcher's `is_allowed_user` answers "may this run", and the
  two are deliberately different questions.
- **`AlertTest` follows `reaper.allowed_users`**, because that is the list
  gating the **Test Alert Match** button which writes those lines — not
  whichever watcher happened to claim the alert.
- **`"*"` is not honoured**, here as it is not by the watchers' own gates, so
  a stray wildcard cannot open one site's on-call output to everyone.
- **`LogSource::App` is always visible.** This narrows who reads a *feature*,
  not who reads the app's own log.
- **Jira and Alerts each own a source too** (`log_jira`, `log_alerts`). They
  had none, so 27 lines carrying ticket keys, comment activity, alert ids and
  acknowledgements went to `App` and were readable by anyone who opened the
  Logs tab. **Changed 2026-12-17:** they are now shown only where the feature
  is actually working for this machine -- on `allowed_users` AND credentials
  (and, for Jira, a site) resolved (`LogVisibility::only_where_working`,
  applied in `App::new` with `jira_enabled` / `alerts_visible_for`). Before
  that they keyed on `allowed_users` alone so a listed user with an expired
  token could read the line saying so; the cost of the change, accepted at
  the maintainer's request, is that such a user now sees nothing from these
  two sources (no `gates: jira=false`) until credentials resolve. The
  watchers' sources keep the list-membership rule.
- **The dropdown is `Sources`, not `On-Call`.** It stopped being an on-call
  filter when those two joined it, and a label that lies about its contents is
  how somebody concludes their rows are not in it. It is also drawn **outside**
  the `alerts_enabled || jira_enabled` block: nested inside, a user on
  `reaper.allowed_users` and on neither Atlassian list had no way to narrow to
  their own output.
- **The shared `gates:` line names none of the five gated features.** It goes
  to `App`, which everyone reads, and it used to print `alerts=`, `reaper=`,
  `pingdom=`, `unhealthy_host=` and `jira=` — telling a user on none of the
  lists that the features exist and what state each was in, which is the one
  thing this rule is for. Each now reports itself to its own source, so the
  person a feature belongs to still gets the whole verdict and nobody else
  learns it is there. `the_shared_gates_line_names_no_gated_feature` scans for
  all five. The reaper line says **both** numbers, because the watcher's gate
  (`reaper_enabled_for`, which needs `enabled`) and the Test Alert Match / Run
  Remediation gate (`reaper.allowed_users` alone) disagree by design, and one
  standing for the other is how a build with `enabled: false` printed
  `reaper=false` with both buttons on screen.
- **The cost, accepted deliberately:** a user off a list now gets *no* line
  explaining why they cannot see a feature. That is the opposite of the rule
  the rest of this file follows, and it is what "make it invisible" means —
  diagnosis moves to whoever can read the allow-list.
- **Every window and panel re-checks its gate** rather than trusting the
  session state that opened it (`render_alerts_window`, `render_jira_window`,
  `render_alert_windows`, `render_jira_ticket_windows`,
  `render_run_remediation_confirm`, `render_ack_all_confirm`,
  `start_alerts_fetch`), dropping the state when the gate is shut. Each is
  reachable only from a gated button today, so this changes nothing now —
  which is the point: it is the half that would fail quietly if a later edit
  opened one of them another way.
- **It is a UI visibility rule, not a security boundary.** The lines are still
  written and still in the process; what this decides is what the app shows.
- **The Jira API trace is one list holding two APIs**, reached with the same
  credentials, so the panel opening is not the same question as a row being
  readable. `ApiCall.kind` is set by the **caller** (`ApiKind::Alerts` in
  `alerts::curl_request`, `ApiKind::Jira` at each `jira.rs` call site) and
  never guessed from the URL — `jira::resolve_base_url` lets the Jira site be
  any company domain, so a URL-shaped guess would be wrong on exactly the
  tenants that configure one. `api_call_is_visible` is pure and tested: an
  alerts-only user sees no ticket calls, a Jira-only user no alert calls, and
  a user with neither gets no checkbox. Jira-only is the shipped state of both
  lists, and is the case that had the panel opening on the alert feed's
  traffic.

### Grafana: acknowledge, terminate, wait for the replacement, escalate

`src/grafana.rs` is the fourth watcher on the same JSM feed, for the Grafana
`Missing-*-Info` alerts (Filebeat, Qualys, Node-Exporter, SplunkForwarder,
Crowdstrike). **On call only.** Order: acknowledge, terminate the instance the
alert's description names, wait for the group's replacement to be fully
running, give the alert `settle_mins` (12) from that moment to clear, and
escalate once (`RE-F`) if it has not. The state machine is pure; the GUI thread
(`start_grafana_poll`) makes every call.

- **`title_contains` is the only rule, and a blank entry names nothing.** Same
  trap as every other list here: an empty string is a substring of everything,
  so `contains_ci` refuses a blank needle. An empty list keeps the watcher dark.
  Adding a new `Missing-*-Info` alert is adding its name to the list.
- **Duplicates are keyed on the ASG, not the alert.** Five alerts usually fire
  for one outage, and the replacement instance raises its own Missing-* alerts
  while it boots. Those are duplicates of the incident: acknowledged, never
  acted on (the replacement's alerts can never terminate the replacement), and
  **recorded on the incident** (`add_duplicate`). The first alert owns the
  incident; a duplicate never refreshes its deadlines.
- **The settle end re-reads the owner AND every duplicate, and escalates if ANY
  is still open** (`grafana::settle_verdict`). The owner names the terminated
  box, and Grafana tends to resolve an alert whose series disappeared — so the
  owner can close because `i-old` is gone while the replacement's own
  `Missing-Filebeat` stays open. Re-reading only the owner silenced exactly
  that page. Still-open evidence beats a failed read of a sibling: one open
  alert escalates at once even if another could not be read.
- **An already-acknowledged alert is left alone** (`if alert.acknowledged`,
  checked on the full read before anything is parsed or acknowledged). Someone
  — a person working it by hand, or this app before a restart — already took
  it, and acting on it could terminate a replacement. **Known limit:** state is
  in memory, so after an app restart mid-incident the replacement's brand-new,
  still-unacknowledged alerts can become an owner and terminate the
  replacement; skipping acknowledged alerts covers every alert from before the
  restart, not ones raised after it.
- **A refusal or a failed terminate holds the slot** (`Phase::Failed`,
  `GrafanaState::failed`) for `replacement_ceiling_mins` (25), and is freed by
  `expire_failed` at the top of every poll. Freeing it at once (the old
  `finish`) let each of the five alerts for one outage become a new owner,
  retry the terminate and page again — a persistent `AccessDenied` was five
  terminate attempts and five pages. Refusals **before the ASG is known** (no
  account context, no ASG tag, an instance read error) take a slot keyed
  `instance <id>`, so they too page once per box. Later alerts in a lockout are
  acknowledged and ignored, with no escalation.
- **2026-10-29: the action is an instance refresh, not a terminate.** After the
  1/1/1 shape check the poll and Run Remediation call `start_instance_refresh`
  (100% min / 110% max healthy, shared with unhealthy host) on the ASG instead
  of `terminate_instance`, so the replacement is up before the old instance is
  terminated. Everything after is unchanged: replacement readiness, the 12
  minute settle, the 25 minute ceiling. A failed refresh escalates and holds
  the slot, as a failed terminate did. `InstanceRefreshInProgress` is treated as
  "replacement already coming": tracked, not paged. The 100/110 setting is
  unverified on a desired=1 group (110% of 1 may round down to no headroom).
- **The 12-minute timer starts at "fully running", not at the terminate.** Ready
  means a group member that is `InService` and `Healthy` in the ASG **and**
  `running` in EC2 (the old instance never counts as its own replacement).
  Serving in the ASG alone is not enough: the agents these alerts are about
  need the box up before they can report.
- **The 25-minute ceiling exists for a replacement that never comes up.**
  `replacement_ceiling_mins` after the terminate, with no ready replacement,
  the watcher escalates anyway. Without it a group that fails to launch would
  wait forever for a timer that never starts. Once the replacement is ready
  the ceiling no longer applies.
- **A failed re-read is retried, never read as closed — but not forever.** At
  the end of the settle window the alerts are re-read by id; if a read fails
  (and nothing is known open) the step comes back next poll and the incident
  neither frees the ASG nor escalates. After `MAX_REREAD_FAILURES` (5)
  consecutive failed polls (`reread_failed`; `reread_ok` resets) it escalates as
  "still open (unconfirmed)" and finishes: a JSM outage or an expired token must
  not mean no page at all, and the escalation goes through Outlook, not JSM.
  `the_grafana_poll_never_treats_a_failed_reread_as_closed` scans the Err arm
  and pins that the give-up is a separate `if` after it. The manual Run
  Remediation re-read is bounded the same way (it re-reads only its own alert;
  it keeps no duplicate state).
- **No health gate, because the group is always 1/1/1 — and that is checked.**
  Min 1, max 1, desired 1: there is no healthy peer to protect and no capacity
  to lose that the ASG will not replace. The premise is now a check, not an
  assumption: before any terminate the group is read and
  `grafana::group_shape_ok` refuses anything that is not exactly 1/1/1, with an
  escalation (and, on the poll, a Failed lockout). The title rules match agents
  that run on **every** host, so five `Missing-*` alerts is what any host that
  stops reporting looks like — without this a hung 3-node Cassandra member or
  the active Vault node would be terminated with no health gate. On the poll it
  runs for the owner only (duplicates cost no extra calls); on Run Remediation
  it runs before anything is acknowledged. **It is a shape rule, not a name
  rule**: a non-Grafana 1/1/1 group would still be terminated. The ASG-tag
  guard (`instance_asg_group`) still applies as well, and `terminate_instance`
  is still the single call site of `terminate-instances`.
  `the_grafana_group_shape_is_checked_before_any_terminate` pins the order on
  both paths.
- **Grafana outranks instance-age.** An alert both could claim goes to Grafana:
  `instance_age::claims` takes `grafana_cfg` and declines it. Reaper and
  unhealthy-host still win over Grafana (`grafana::claims`). Precedence for
  Test Alert Match / Run Remediation: reaper > unhealthy host > Grafana >
  instance-age > pingdom. `start_instance_age_poll` carries
  `#[allow(clippy::too_many_arguments)]` for the extra parameter.
- **Gates:** `grafana.enabled` plus a named user in `allowed_users` (`"*"` is
  NOT honoured), a non-empty `title_contains`, Live mode, JSM credentials and
  the escalation mailbox. `grafana_gate_report` names each dark state at
  startup, to the Grafana log source (visible only to users listed by name in
  `grafana.allowed_users`). Ships closed.
- **Test Alert Match never acknowledges and never terminates.** The Grafana arm
  of `start_alert_dry_run` reads the description, resolves the instance and ASG,
  reports what a real run would do, then escalates like every other route
  (`nothing_in_the_grafana_test_path_acknowledges_or_terminates`). **Run
  Remediation** runs the real sequence behind its confirmation and needs the
  user on `grafana.allowed_users`.
- **Poll resolution is `poll_secs` (30), not 5s.** The replacement watch runs
  once per poll, not every 5 seconds as the original spec said. Readiness is
  noticed up to 30s late, which is small against a 12-minute window.
- **Known and left alone:**
  - The shared Test Alert Match escalation tail (used by every route) still
    prints the mailbox address in its log lines. Pre-existing; the Grafana
    watcher's own poll-thread escalation log does not
    (`the_grafana_escalation_log_never_carries_the_mailbox_address`).
  - Manual Run Remediation and the poll share no ownership: a person running
    it on a duplicate raised by the replacement can terminate the
    replacement, and the two paths escalate independently.
  - The poll acknowledges before it knows the group's shape, so a refused
    non-Grafana host's alert is silenced in JSM; the escalation email is what
    rings instead.
  - There is no toolbar notice for Grafana (instance-age has one); the log
    carries the same information.

### Disk utilization: acknowledge, grow the data volume, comment

`src/disk_grow.rs` is the fifth watcher on the same JSM feed, for
`[EC2]: <env>-Cassandra-100-DiskUtilization-Warning` / `-Critical`. **On call
only.** Order: acknowledge, read the box over SSM, grow the **larger** EBS
volume (`modify-volume`), wait until the new size is usable, grow the XFS
filesystem, post the `df -h` before/after on the alert, and say nothing more
when it worked. The state machine and decisions are pure (`disk_grow.rs`); the
GUI thread (`start_disk_grow_poll`) makes every call. Spec:
`docs/superpowers/specs/2026-10-28-disk-utilization-watcher-design.md`.

- **A title must carry BOTH `[EC2]` and `DiskUtilization`**
  (`disk_grow::TITLE_MARKERS`, case-insensitive, hard AND in code like reaper's
  title word). **Kafka disk alerts are deliberately not claimed**: a different
  alert family with a different fix. The two markers alone do **not** keep
  them out — `[EC2]: dev1-Kafka-100-DiskUtilization-Warning` carries both — so
  `identifies` also requires the title NOT to contain `kafka`
  (`disk_grow::EXCLUDED_TITLE_WORD`, case-insensitive, a hard-coded AND like
  reaper's title word, not a config value).
  `an_ec2_kafka_disk_alert_is_never_identified`. `claims` yields to reaper, unhealthy host and
  Grafana, so it never takes what they take.
- **Two-key gate, `"*"` not honoured**: `disk_grow.enabled` AND a named user in
  `allowed_users` (`disk_grow_enabled_for`). This acknowledges a live page and
  changes live volumes, so a stray wildcard must not arm it. Ships closed. Live
  mode only; JSM credentials and the escalation mailbox are required, and each
  dark state names itself at startup to the Disk Utilization log source.
- **On call only, and a failed lookup counts as off call.** No acknowledge, no
  timer, no resize. It is checked at **first sighting**: a *running* incident
  carries on regardless of the rota, because stopping between `modify-volume`
  and the filesystem grow leaves a grown volume under a small filesystem.
- **Excluded environments are ignored entirely** — not acknowledged, not
  commented, not escalated. Matching is case-insensitive on `MMODAL_ENV`; a
  blank entry names nothing.
  - **An unreadable environment is not "not excluded".** While *any* exclusion
    is configured, an alert whose environment is blank or carries `{ } % < >`
    (`disk_grow::environment_unreadable`) does **nothing at all**: no
    acknowledge, no resize, no escalation, one Warn, marked seen. It keeps
    ringing for a human. Reading "blank" as "not excluded" acknowledged and
    resized an excluded environment whose tag had not rendered — the feed does
    serve unrendered templates. The cost, accepted: such alerts are never
    auto-handled while an exclusion list exists. With no exclusions configured
    behaviour is unchanged.
    `an_unreadable_environment_is_left_alone_while_anything_is_excluded` pins
    the guard before every acknowledge/escalate/grow.
- **The data volume is the larger one** (`choose_volume`), refusing — and
  escalating — when only one volume is attached, the two largest are the same
  size, or the larger one is the root volume. Each is a case where "larger" no
  longer means "data", and guessing grows the wrong disk. The volume list is
  strict: a missing `Size`, or an attachment that is not this instance's and
  `attached`, fails the whole read rather than defaulting to 0 GiB or taking a
  multi-attach volume's other attachment.
- **On the box the device is found by volume serial, not name.** An NVMe
  device's serial is the volume id without the dash; `/dev/sdf` never matches
  `nvme1n1`. `/data` is the *expected* mount but **not a gate**: the larger
  volume is the data volume by definition, so a different mount proceeds and is
  logged locally only (never in the comment). XFS only; LVM, RAID, a partition
  layout the script cannot handle, an unmounted device or another filesystem
  **escalate**. The mount reaches the script as a whitelisted parameter, and
  both scripts are scan-tested (`PROBE_SCRIPT` read-only by allow-list;
  `FS_SCRIPT` only grows).
- **Sizes: +1 TB (1024 GiB), then +10% rounded up** (`growth_options`).
  - **+10% is tried only after an explicit AWS refusal**
    (`classify_modify_error` -> `Refused`). Options over the volume type's
    maximum are dropped, so at the ceiling only +10% (or nothing, then
    escalate) applies.
  - **AWS allows one modification per volume per 6 hours.** A rate-limit
    reply is `RateLimited`: it **escalates without trying 10%** (the next size
    would be refused for the same reason), and a failed instance **holds its
    slot for `FAILED_HOLD_MS` (6h)** so the other alerts for it neither retry
    nor re-page inside that window.
  - **An ambiguous failure (timeout, unparsed reply) is never retried.** The
    size is re-read (`disk_grow_resize`'s `read_size`): larger than before
    means it landed; anything else, or a failed read, escalates.
    `IncorrectModificationState` is classified Ambiguous, so it escalates rather
    than falling through to +10%.
    `a_modify_error_that_is_ambiguous_is_never_retried_with_another_size`.
  - **`modify-volume` has exactly ONE call site** (`modify_volume`, reached only
    from the `NextMove::Full` arm of `disk_grow_grow_once`; refuses outside Live
    and on a bad id itself). A scan test pins the count and that an
    already-acknowledged alert never reaches it. A local refusal reuses
    `ModifyError::Refused`, so the log line says "refused", never "AWS refused".
    An SSM error from a probe or the fs script means "unknown, re-probe" and
    can **never** trigger another `modify-volume`.
- **It is a multi-poll state machine, not a blocking thread.** Modify ->
  wait until the volume is usable (`optimizing`) -> filesystem grow -> comment
  -> keep the toolbar line while optimizing (`transition`, `Phase`). The
  filesystem does not wait for `completed`; optimizing can take hours.
  - **Flashing yellow `<instance> growing`** (`disk_grow_growing`), not
    clearable (`has_clearable_status` excludes it, scan-tested), removed by
    `GrowEnded` on **every** terminal arm.
  - **The 12h `optimize_ceiling_mins` stops the flashing and does NOT
    escalate** — the grow itself succeeded. The poll enforces it itself,
    *before* reading the modification state, so an Unknown or unreadable state
    cannot flash for ever. An unreadable state in `Modifying` past
    `usable_wait_mins` escalates instead.
  - An unreadable state read logs and retries; it is never read as complete.
- **The filesystem grow's `OK` verdict is not trusted.** `growpart` reporting
  `NOCHANGE` and `xfs_growfs` exiting 0 on an unchanged filesystem both read as
  OK. `disk_grow_fs_with` therefore: requires the device to be ahead of the
  filesystem *before* growing (else `Unknown`, the size has not reached the box;
  retried, escalating after `DISK_GROW_MAX_FS_UNKNOWN` = 10 polls); **re-probes**
  after; and requires the filesystem larger than recorded **and** the device no
  longer ahead. Anything else is `Failed`. `fs_plan` also finishes a grow whose
  *answer was lost* (SSM error after the script ran): device not ahead but the
  filesystem larger than `Incident.fs_bytes_before` is treated as grown, and no
  second grow runs.
- **The alert comment is ONLY the two `df -h <mount>` blocks, before and
  after** (`alert_comment`), at the user's instruction: no volume id, no EBS
  sizes, no mount remarks. Both blocks come through `df_h_for_mount` (header +
  the one row), never raw script output, so the "after" cannot carry anything
  else; the "after" comes from a **fresh probe**, not the grow script's output.
  `the_disk_grow_comment_is_built_only_from_alert_comment` pins one `add_note`
  call fed only by `alert_comment`. A failed post is `Failed` and escalates.
- **An alert that is already acknowledged is recovery-only and is never
  resized** (`disk_grow_next_move`). Someone — a person, or this app before a
  restart — took it. The one thing worth doing is finishing a grow this app
  started: `recovery` tracks the incident **only** when the volume is
  `Modifying`/`Unknown`, or `Optimizing`/`Completed` while the box still shows
  less than the volume's size (`device_bytes < size`). Anything else is
  `Nothing`: the filesystem already fills the device, and tracking it would
  wait for a grow that happened and page falsely. "Never modified" is `Nothing`
  too, or every alert a person acknowledged by hand would page. A failed state
  read escalates. This arm has no `modify-volume`
  (`a_restart_mid_resize_tracks_the_grow_and_never_resizes`).
- **A filesystem-only path (device already ahead) still starts an incident**
  in `Optimizing`, so later alerts for the instance are duplicates; otherwise
  the next unacknowledged alert would become an owner and resize again.
- **Duplicates are keyed on the instance**; the first alert owns the incident.
  Later ones are acknowledged and otherwise ignored, never refreshing the
  owner's deadlines.
- **No success escalation.** Success ends silently and the alert closes on its
  own. **Escalation reuses `RE-F`** (`OutcomeCode::Failure.as_str()`), subject =
  code and time only; instance, account, environment and sizes stay local.
  `the_disk_grow_escalation_subject_carries_only_the_code_and_the_time`. An
  alert with no usable instance id, or no configured profile, escalates and does
  nothing else (no acknowledge — JSM keeps ringing as well). A failed
  escalation is never retried, as everywhere.
- **The alert-note endpoint was ASSUMED, not verified.**
  `alerts::add_note` posts `{ops_base}/alerts/{id}/notes` with `{"note": …}`,
  taken from the Opsgenie-compatible API. It could not be checked offline.
  **Verify on first live use** that the note actually lands; a wrong endpoint
  fails the comment step, which escalates.
- **Test Alert Match is read-only for this route** (`start_alert_dry_run`):
  reads the volumes and the box, reports the volume and mount it *would* grow,
  and never acknowledges, resizes or posts a note. It escalates like the other
  routes (that is what Test Alert Match is for). Precedence: reaper > unhealthy
  host > Grafana > disk utilization > instance-age > pingdom > custom.
- **Run Remediation** (also on the row menu) needs the user on
  `disk_grow.allowed_users` and **refuses, with a sentence and nothing run**,
  an excluded or unreadable environment, and a volume whose modification is
  `Modifying`/`Optimizing` — all *before* acknowledging. It waits for the grow
  to finish on its own thread and puts up **no toolbar line**.
- **Visibility.** The Disk Utilization log source is visible only to users
  **listed by name** in `disk_grow.allowed_users` (`"*"` does not open it), and
  it has a **Manage Fixes** row, `Disk Utilization (EC2)`. The shared `gates:`
  line does not name it.
- **The poll reads the modification state before any resize**
  (`disk_grow::resize_gate`, in the `NextMove::Full` arm). A modification in
  flight (`Modifying`, `Optimizing` or an unrecognised state) is tracked as a
  recovery incident through `recovery`, never resized again; an unreadable
  state escalates; only completed, failed or "never modified" resize. This
  closes the manual-run/poll race, an off-call manual run followed by a shift
  start and a restart after a failed owner acknowledge. A volume AWS has
  never modified may answer `describe-volumes-modifications` with
  `InvalidVolumeModification.NotFound` rather than an empty list;
  `volume_modification_state` maps that to "never modified" (resize), or the
  first grow of any volume would escalate. **Unverified against a real
  volume.** When a modification is in flight and the box already shows the
  full size, the poll (which has already acknowledged) escalates rather than
  staying silent, so a volume still optimizing past the 12h ceiling can page.
  `the_poll_reads_the_modification_state_before_any_resize`.
- **Log gzip and the no-grow apps.** Every fresh disk alert the poll handles first
  runs `assets/scripts/disk_grow_gzip.sh` over SSM: gzip every regular file
  under `/var/log` last modified before today's midnight (box time), skipping
  already-compressed files, wtmp/btmp/lastlog/faillog and the journal. Nothing
  is deleted; `gunzip` restores. A gzip failure is logged and the grow goes on.
  Titles containing a `no_grow_title_words` entry (shipped `["reaper"]`) are
  never grown: acknowledge, gzip, wait `no_grow_wait_mins` (12) for the alert
  to close, escalate (RE-F) if still open (or unreadable at the deadline). A
  gzip error escalates at once. **Reaper no longer claims disk-utilization
  alerts** (`reaper::identifies` returns false for them), so a reaper-titled
  disk alert reaches this watcher instead of `compose down`. An already
  acknowledged alert is left to a person, so an app restart during the
  12-minute wait drops the timer. Test Alert Match runs the script with
  `RE_DG_DRY=1` (counts only) and reports the no-grow path.
- **More than one data volume (`/data` and `/data2`).** With two volumes
  (root + one data) the larger is grown only when its use is above the same
  threshold (a use% the box cannot give is left to the grow chain). With three or more,
  `disk_grow::choose_targets` picks every non-root volume mounted at one of
  `disk_grow.data_mounts` (default `/data`, `/data2`) whose `df` use% is
  **above** `grow_above_pct` (79, i.e. 80% or more): one or both. None above is an escalation,
  not a quiet success. Each volume is its own incident (`Incident::key` =
  `instance|volume`), each posts its own before/after note, a failed one
  escalates without dropping its sibling, and the toolbar line/cooldown line
  changes only when the instance's last volume ends. **Run Remediation grows
  an alert someone else already acknowledged** (it works on a fresh copy);
  only the unattended poll refuses to resize an acknowledged alert.
- **The alert names the mount** (`disk_grow::alert_mount`: its `mountpoint`
  property, e.g. `/data2`). When present, exactly the non-root volume mounted
  there is grown, whatever its use now (the alert is the evidence, and the
  gzip that runs first may have freed space); `/` is refused outright, and
  `resolve_data_device` refuses any disk or partition holding `/` on every
  path. Absent or unrendered, the data-mount/threshold rules above apply.
  **The alert window shows the alert's notes** (`alerts::fetch_notes`,
  `GET .../alerts/{id}/notes`, endpoint assumed like `add_note`'s and
  unverified live); a read failure is shown in red, never as "no notes".
- **24-hour cooldown per instance** (`disk_grow.cooldown_mins`, 1440).
  `DiskGrowState::cool` runs when the poll starts a fix on a fresh alert, so it
  covers every outcome (grown, escalated, closed, timed out). A later alert for
  that instance inside the window is left alone: **not acknowledged**, no gzip,
  grow or escalation (`Begin::Cooling`); it keeps ringing for a person. It starts when the fix begins, not when it
  ends, and an app restart clears it. Run Remediation ignores it.
- **The poll claims the shared in-flight set** (`ReaperInFlight`, the one Run
  Remediation's `claim_in_flight` uses) for each new alert before its chain;
  an alert a person is remediating is skipped **without** being marked seen,
  so the next poll looks again. Manual and poll runs on one alert cannot
  overlap. `the_poll_claims_the_shared_in_flight_set_before_the_chain`.
- **`acked` counts as acknowledged** (`disk_grow::alert_acknowledged`), as
  well as the `acknowledged` flag: JSM's third status, which some replies
  carry without the flag.
- **On an already-acknowledged alert a failed modification is not ours.** The
  volume's latest-ever modification can be months old: `recovery` reads
  `Failed` as nothing to do, with one Warn — no page, no 6h hold. A failed
  state *read* still escalates.
- **Consequences worth knowing:**
  - **A failed incident holds its instance for 6h** (`FAILED_HOLD_MS`), so
    later alerts for that box are acknowledged by this app and otherwise
    ignored for that window — nobody else is paged by them; the one
    escalation is the page.
  - **Seen-state is in memory.** After a restart an incident that already
    escalated can escalate again — the filesystem-only path failing again, or
    recovery hitting an unreadable state, are the ways.
  - **The filesystem-only path fails at once on an `Unknown`** (no clear
    answer from SSM), while a running incident retries
    `DISK_GROW_MAX_FS_UNKNOWN` (10) polls first.
- **Known and left alone:**
  - **Errors on an already-acknowledged alert still escalate**, unlike Grafana,
    which leaves acknowledged alerts alone. If a person was working it, this
    pages about their incident.
  - **The manual wait loop mirrors the poll's running-incident step**; a shared
    step function would remove the drift risk.
  - **`IncorrectModificationState` from `modify-volume` escalates**
    (Ambiguous) rather than trying +10%; the state read before the resize
    makes it rare.
  - **The dry run still escalates for an excluded or unreadable environment**,
    and its plan line says "a real run would acknowledge/resize" even where the
    manual refusal would fire.
  - **The fs script's `NOCHANGE` detection reads only the first line** of its
    output; the post-grow re-probe is what actually decides.
  - **First live use**: arm one environment only, run Test Alert Match on a
    real alert, then Run Remediation on a low-risk box before leaving it to the
    poll, and confirm the alert note posts.

### Node exporter watcher: probe, re-run the playbook, or refresh

`src/node_exporter_fix.rs` (pure: claim, subject parsing, occurrences,
batches, probe parsing, the incident state machine) is the sixth watcher on
the JSM feed, for `[EC2]: <env>-Cassandra-Missing-Node-Exporter-Info`. The GUI
holds the poll thread (`start_node_exporter_poll`) and, on the main thread,
the playbook batch driver (`start_node_exporter_batch` /
`poll_node_exporter_batches`). **On call only**; a failed on-call lookup
counts as off call. Spec:
`docs/superpowers/specs/2026-11-30-node-exporter-watcher-design.md`.

- **Gate:** `node_exporter_fix.enabled` AND a named user in `allowed_users`
  (`"*"` NOT honoured), a non-empty `title_contains`, a non-empty
  `allowed_environments`, Live mode, JSM credentials and `MY_ID`. `node_exporter_gate_report` names each dark state
  to its own log source (**Node Exporter**, visible only to users listed by
  name); the shared `gates:` line does not name it. Ships closed.
- **The alert cannot name the instance** (node exporter is what reports the
  id; `Instance ID` arrives as an unrendered template and is ignored). The
  subject is `Application` / `Environment` / `Account` / `Region` from the
  description, each refused if blank or carrying `{ } % < >`, and
  whitelisted (`is_safe_token`, `is_safe_region`) before any of it reaches
  a shell or an `aws` argument. Hosts are every *running* instance tagged
  `ApplicationName=<app>` and `MMODAL_ENV=<env>` (exact, case-insensitive),
  matched in Rust rather than in a describe filter.
- **Two occurrence limits, key = `ENV|app`** (environment upper-cased, app
  lower-cased), counted per 24h sliding window (`occurrence_window_mins`):
  - playbook path: `max_occurrences` **2** — the third inside the window is
    left alone;
  - ASG refresh path (`refresh_applications`): `refresh_max_occurrences`
    **1** — the second is left alone. Node exporter is baked into those
    instances' userdata, so a repeat means the refresh did not fix it.
  - **Left alone means NOT acknowledged**, one Warn, nothing else — it keeps
    ringing for a person. **And it is not recorded**: only incident starts
    count, so the window re-arms by itself as starts age out.
  - The count is taken first and the acknowledge is the first action.
- **`allowed_environments` scopes it** (MMODAL_ENV values, trimmed,
  case-insensitive; a blank entry names nothing; **empty = no alert is
  handled**, and the gate says so, shipped `[]`). It is checked right after
  the subject is parsed and before anything is claimed, counted or
  acknowledged (`node_exporter_fix::environment_allowed`): an alert from any
  other environment is left completely alone, one Warn, and keeps ringing.
- **A duplicate** (a new alert while that key's incident runs) is
  acknowledged and otherwise ignored; it is not counted and never refreshes a
  deadline. **It is not orphaned:** every incident end (`ne_finish` — done,
  closed, escalated, backstopped, refresh end) hands its duplicates on, and
  each is re-read (`NE_DUP_MAX_READS`, 5 polls) and escalated if still open
  or still unreadable (`ne_duplicate_decisions`; never assumed closed) —
  otherwise a duplicate the fix itself caused would stay acknowledged, open
  and silent after the owner closed. Already-acknowledged alerts (the flag
  or status `acked`, `ne_leave_acknowledged`) are left alone before
  counting.
- **ASG apps never consult SSM.** No probe, no reachability check, no
  escalation for an offline agent: read each instance's
  `aws:autoscaling:groupName` (any unreadable -> refuse the run and
  escalate), `start_instance_refresh` per distinct group (the single call
  site, 100% min / 110% max), wait for `Successful` (bounded by
  `refresh_ceiling_mins`, 45), settle `settle_mins` (12), re-read.
  **The app never closes the alert on this path** — nothing was verified by
  a probe. `InstanceRefreshInProgress` is tracked, not paged.
  **The 100/110 setting is unverified on a desired=1 group** (110% of 1 may
  round down to no headroom), as for Grafana.
- **Playbook path: the read-only probe decides who gets the playbook.**
  `node_exporter_probe.sh` over SSM, six checks, each printing its own
  runtime-assembled `__NE_<CHECK>_OK/FAIL__` marker matched as a whole line
  (a missing marker is a failure): (1) `/usr/bin/node_exporter` executable
  and `--version` = `node_exporter_version`; (2) `systemctl is-active` =
  active and `is-enabled` = enabled; (3) the unit file exists; (4) port 9100
  LISTENing and owned by `node_exporter` (`ss -tlnp`); (5) at least one
  `/usr/local/sbin/*collector*.sh`, each with a root cron entry, plus the
  `service_monitor.py` entry (crontab contents never logged); (6) a `.prom`
  in `/opt/node_exporter/metrics/` newer than `metrics_fresh_mins`.
  **Never a curl**: the exporter runs a TLS web config, so a plain HTTP
  request fails on a healthy host. Read-only is a scan test. An unreadable
  probe from a reachable box is unhealthy.
- **SSM-unreachable hosts escalate once, at once, and the reachable ones are
  still fixed.** The incident is not finished by that escalation; it carries
  on with the rest, and `inc.escalated` keeps it to one page.
- **Batches of `batch_size` (5), sorted by id, one at a time**: one
  `ansible-playbook deploy_node_exporter.yaml -e host=<app> --limit <batch>`
  per batch via `ansible_deploy::steps_many`; the next starts only after the
  previous batch's done marker. Not clean (`deploy_verdict`: rc 0 and a
  recap with no failed/unreachable) -> that batch is retried once; a second
  failure stops the rest and escalates. After the last batch: settle 12
  minutes, re-read; still open -> re-probe **only the fixed hosts**; all
  healthy -> `alerts::close_alert`; any unhealthy -> escalate.
- **An escalated alert is left open**, including when the fixed hosts
  re-probe healthy after an unreachable host already escalated: the alert
  still covers that host, and closing it would bury the page.
- **The escalation contract: exactly one signal per path, then `finish`.**
  2nd batch failure and a failed refresh -> the `take_escalation(key)` edge
  only (never `BatchNext::Escalate`'s value); the refresh ceiling ->
  `Step::EscalateRefreshCeiling` only; settle-end still-open and re-probe
  unhealthy -> the caller escalates itself. Every escalation is
  `escalate_by_assigning`, **at most once per ALERT**, never retried: the
  owning alert once per incident, and each still-open duplicate once, on its
  own, when the incident ends.
- **Batch replies are matched by generation.** Each `DeployBatch` carries a
  per-dispatch `generation`, echoed in `BatchDone`; `ne_route_reply` accepts
  only the incident's outstanding one. An incident that ends with a batch
  still out (the 2h reply backstop, `NODE_EXPORTER_BATCH_REPLY_CAP`) keeps
  its hosts claimed in `NeLateClaims` until that generation's reply or
  `NODE_EXPORTER_LATE_CLAIM_CAP` (**6h**), so a fresh incident cannot deploy
  onto a host a stuck run may still be touching.
- **Each incident gets its own bastion tab** (`open_bastion_session`, never
  `ensure_bastion_session`, which reuses any tab on that bastion). The tab is
  reused for that incident's next batch only after a done marker; a hung or
  capped batch gets Ctrl+C + `unset` and its tab is marked dead. Manual
  Scripts runs never reuse a driver tab (`pick_reusable_tab`). The account's
  inventory must be loaded in the app, or every batch refuses (and the
  incident escalates after its retry). **When the incident ends** the poll
  sends `CloseIncidentTabs { key }`; the main thread marks that key's tabs
  dead at once and closes each (`close_connection_tab`) as soon as no
  running batch uses it (`ne_tabs_ready_to_close`), so no logged-in shell
  with the typed vault line is left open.
- **Manual runs and the watcher exclude each other per host.** Fix Missing
  Agent Info claims `instance:<id>` for every host it will touch (per-host
  agent workers and the ansible run alike) and `node_exporter:<ENV|app>` for
  each whole application group, all or nothing (`claim_manual_hosts`), and
  refuses naming the host or group the watcher holds. One run claims a host
  once: a combined agent + node-exporter run shares its agent workers' guards
  with its node half (`claim_manual_hosts_sharing`, `Arc` guards released when
  the last holder ends) instead of refusing itself; the watcher's claims
  likewise make it skip a host or key a manual run holds. Claims are released
  when the worker / run ends. A group's hosts come from the loaded inventory.
- **Replies before the backstop.** Queued deploy replies are routed before the
  2h backstop judges a batch lost (`ne_batch_lost`), so a reply that waited
  out a Manage Fixes pause advances the incident instead of escalating it.
  Timestamps after the first probe sweep and the refresh starts are taken
  fresh.
- **The vault password: the box first, the Windows credential only for a
  named few** (`ne_vault_password_source`, pure and tested). Each batch reads
  the Fix Missing Agent Info dialog's **"Ansible vault password" box** first
  (as typed, while the dialog is open or minimized; blank = absent). Only if
  that is blank, and only when the OS user is on
  `node_exporter_fix.windows_credential_users` (ships `[]`, `"*"` not
  honoured, blank names nobody; `Features::node_exporter_windows_credential_for`,
  resolved once in `App::new`), is `jsm_auth::ansible_vault_password` called:
  Credential Manager generic credential `ec2_manager/ansible_<ENV>` (ENV
  upper-cased), `ANSIBLE_VAULT_PASSWORD_<ENV>` overriding; store it with
  `cmdkey /generic:ec2_manager/ansible_DEV1 /user:ansible /pass`. Anyone not
  listed never reaches that lookup at all. **The app never mentions the
  credential** (at the maintainer's request, as it is for one person): the
  refusal says only that no vault password was available and to enter it in
  the box, and `nothing_the_app_shows_for_the_batch_driver_names_the_windows_credential`
  scans the driver, refusal, gate and dialog paths. Missing from both = that
  batch refuses, never prompts.
  - **The box only counts for the environment it was typed for.** The
    password is per environment, so the box is used only when the dialog's
    environment (`node.env_name`) equals the batch's, trimmed and
    case-insensitive; a dialog with no environment chosen never matches.
    Otherwise the box is treated as empty: a listed user falls through to the
    Windows credential, everyone else is refused. Without this a DEV2
    password left in the box was tried on a DEV1 incident, failed twice and
    escalated, and the correct stored DEV1 credential was never read
    (`the_box_counts_only_for_the_environment_it_was_typed_for`).
  - **Reaching the box needs BOTH `node_exporter_fix.allowed_users` and
    `agent_remediation.allowed_users`**: the box lives in the Fix Missing
    Agent Info dialog, which `agent_remediation` gates.
  - **Scripts -> Ansible Deploy and Fix Missing Agent Info share one dialog
    slot** (`agent_rem_dialog`): opening either while the other is open
    replaces it with a fresh dialog and an empty box. The same environment
    rule applies to the Ansible-only dialog; there is no special case.
  - None of this is said in the app's UI. It is read only
  in the driver, typed only into the bastion tab (base64), and **secret
  steps are masked in the log**: `run_script_worker` logs every step through
  `step_log_text`, which shows a step beginning with a space (the
  `HISTCONTROL=ignorespace` convention) as `<hidden: secret line>`.
- **Precedence** (Test Alert Match / Run Remediation / custom alerts):
  reaper > unhealthy host > Grafana > disk utilization > **node exporter** >
  instance-age > pingdom > custom. `instance_age::claims` takes the node
  exporter config and yields to it; Grafana's `Grafana-Missing-Node-Exporter-Info`
  is not a substring of the Cassandra title, so the two never collide.
  Custom alerts yield to this watcher only while it is armed for the user
  (`custom_alerts_should_skip`), as for disk utilization.
- **Test Alert Match only assigns the alert**, as for every route; it never
  acknowledges, probes, deploys, refreshes or closes
  (`test_alert_match_for_this_route_never_acknowledges_or_deploys`).
  **Run Remediation refuses this route for everyone**, with a sentence:
  off `node_exporter_fix.allowed_users` it says so, on it it says "not
  supported yet — use the watcher". The incident flow lives inline in the
  poll thread and is not factored for a one-off run; a second copy would be a
  second deploy path with its own claims to get wrong.
- **Manage Fixes row** `Node Exporter (EC2)` (`fix_pause::Fix::NodeExporter`);
  the poll checks it first thing every loop. A deploy reply that arrives
  while paused waits in the channel.
- **`alerts::close_alert` is ASSUMED, not verified**: `POST
  {ops_base}/alerts/{id}/close` with `{}`, the Opsgenie-compatible shape. A
  failed close is logged (Warn) and not escalated — the fix verified healthy.
  **Verify on first live use.**
- **State is in memory**: occurrence history, duplicates and late claims are
  lost on restart.
- **First live use:** list exactly ONE environment in
  `allowed_environments`; run Test Alert Match on a real alert first; confirm
  the close endpoint on a real alert before relying on it; watch the first
  batch's tab (unattended SSM login and `sudo` for the person login on a real
  bastion are unverified, as are the describe filter and the
  `InstanceRefreshInProgress` fallback). Also know before arming:
  - the account's **inventory must be loaded in the app** for playbook
    batches — otherwise every batch is refused, retried once, and escalated;
  - the driver runs on the **egui main thread**: its behaviour with the
    window minimized or the session locked is **UNVERIFIED**;
  - an **app restart mid-incident** leaves an acknowledged alert, which the
    restarted app then skips as already acknowledged (a person must finish it);
  - after a backstop, the `node_exporter:<key>` and host claims can stay held
    for up to **6h**;
  - a vault password from the **Windows credential** is trimmed
    (leading/trailing whitespace dropped); one from the **box** is used as
    typed, as the manual Fix Missing Agent Info run uses it;
  - unless you are on `windows_credential_users`, a batch only runs while
    the Fix Missing Agent Info box holds the password (keep the dialog open
    or minimized; closing it discards the box).

### Custom alerts: Add/Update alert (Alerts window)

User-defined watchers: match text in an incoming JSM alert, acknowledge after N
minutes, optionally escalate with the same `RE-F` email. Spec:
`docs/superpowers/specs/2026-10-14-custom-alerts-design.md` (gitignored, local).

- **Where the code lives:** `src/custom_alerts.rs` (model, validation, pure timer
  state machine), the GUI's `start_custom_alerts_poll` (the only thread that
  makes calls) and `render_custom_alert_dialog` (the Add/Update dialog).
- **Gate:** `custom_alerts.enabled` AND a named user in `allowed_users`
  (`names_user`; `"*"` is NOT honoured, because this acknowledges and can ring a
  phone). Shipped off with nobody listed. It also needs the Alerts feature. The
  gate closes every surface in the spec's table: button, dialog (re-checked every
  frame), poll thread (never started), saved alerts (ignored), log source,
  `gates:` line and the Logs source dropdown.
- **Timeline:** acknowledge at N minutes, escalate at N + wait, both measured from
  first sighting. Escalation is one `RE-F` email, once.
- **On call only:** no acknowledge, timer or escalation off call or when the
  on-call lookup fails. Off-call periods do NOT freeze or re-base timers: watches
  from an earlier on-call shift keep running and can fire together when you come
  back on call (Pingdom has the same shape).
- **Built-ins win:** an alert the Pingdom, unhealthy-host, reaper, Grafana or
  instance-age watchers claim (`dry_run_route`) is skipped. **Disk utilization
  counts only while it is armed for this user** (`disk_grow_enabled_for`,
  `custom_alerts_should_skip`): it claims every `[EC2] DiskUtilization` title
  with no config at all, so on the shipped closed build it would otherwise
  swallow those alerts from custom alerts with nothing acting on them. When two custom alerts match, the first
  saved wins.
- **Duplicate rule:** keyed on alert id, no environment grouping; each matching
  alert is its own incident.
- **Restart re-times:** timers are in memory; a still-open alert is timed again
  from the restart.
- **Delete/rename drops timers:** so nothing rings for a removed alert. Other
  edits apply from the next poll without re-timing.
- **Already acknowledged is left alone, but not our own acknowledge:** the poll's
  re-read decides with the pure `custom_alerts::reread_verdict(status,
  acknowledged, acked_by_us)`. Closed always wins; an alert acknowledged by
  someone else is dropped; an alert acknowledged by THIS watcher
  (`ack_succeeded`) keeps timing so its escalation still fires. A failed
  acknowledge does not count as "by us". This stops the watcher cancelling its
  own escalation. It relies on `alerts::fetch_alert` filling `Alert.acknowledged`
  (`alerts.rs` `from_raw`).
- **The page says almost nothing:** the email carries only `RE-F` and a time; the
  alert name is local (app log only). The escalation log line says only "sent":
  the mailbox address never goes in a log line.
- **Persistence:** `config.ini` `custom_alert=` lines, with name and match text
  base64'd.
- **Shared state:** the definitions `Arc<Mutex<Vec<_>>>` is the only shared state
  between the dialog and the poll thread.
- **Known and left alone:** `seen` (alert ids already timed) is never pruned;
  growth is small and it is what stops an alert being re-timed after it closes. A
  failed acknowledge is never retried.
- **Deferred, not built:** a periodic heartbeat log line (`watching_count` exists
  but is unused), and a red (not grey) note for a failed config write in the
  dialog.
- **A live test pages.** It sends a real escalation: a real `RE-F` email, then a
  call and a Telegram message. Do not run one without telling whoever is on call.

### Jira Tickets (the ticket list and the ticket view)

`src/jira.rs` reads the Jira **issue** API — a different API from the JSM Ops
alert feed, reached with the *same* credentials. The **Jira Tickets** button
(beside Alerts) opens a list of your open tickets; clicking one opens a ticket
window, and a search box opens any ticket by key.

- **No new secret, and no second resolution.** The Atlassian email, API token
  and cloud id are the ones already resolved once at startup for Alerts
  (`App::alerts_auth`), and `jira.rs` takes `AlertsAuth` rather than declaring
  a near-identical `JiraAuth`. `assets/scripts/oncall_probe.sh` had been
  reading `https://api.atlassian.com/ex/jira/<cloud_id>/rest/api/3/myself`
  with that token since before this feature existed.
- **The Jira site is not necessarily the alerts tenant, and that is the
  failure this feature shipped with.** The JSM Ops feed is addressed by cloud
  id through `api.atlassian.com/ex/jira/<cloud_id>`; an org can run Jira on
  its own domain entirely. Addressing the alert feed's tenant then returns
  HTTP 200 and an **empty** ticket list — a valid answer about the wrong
  site, indistinguishable from having no tickets. `jira::resolve_base_url`
  layers `JIRA_BASE_URL` → `features.json` `jira.base_url` → the cloud-id
  form, so a build that configures nothing behaves as it did before.
  - **`base_url` is in `features.json` at the maintainer's explicit request**,
    against this file's usual rule — that file is committed, so the domain
    lands in git, which is why every *other* tenant-identifying Atlassian
    value resolves from the environment or Credential Manager (see
    `jsm_auth`). `JIRA_BASE_URL` overrides it, so a machine can point
    elsewhere without committing anything.
  - **The resolved site is logged at startup** (`jira: reading tickets from
    …`). Nothing else in the log would say which site an empty list came
    from, and that ambiguity is what cost a debugging round trip.
  - **`resolve_base_url` is forgiving about input**: a bare host, a trailing
    slash, and a pasted URL that already carries `/rest/api/{2,3}` or
    `/search/jql` all normalise to the same base. It is typed by a human out
    of a browser bar or a working curl command. A scheme-less host is
    upgraded to `https`, never `http` — a token travels on it.
- **API v3, and search is `POST /search/jql`.** Atlassian removed the old
  unsuffixed `/search`, and the v2 spelling of the replacement is not
  dependable — a real tenant served v3 and only v3. POST because that is the
  form proven against that tenant, and it keeps a long JQL out of a URL that
  gets logged and rendered.
- **v3 means the description is ADF**, so `description_text` flattens it: a
  recursive walk that keeps the words and the paragraph shape and drops
  formatting marks. It **also accepts a plain string**, which is what v2
  returns — one function, either payload, rather than a version to track.
  A mention keeps its name and a link its URL, because those are content
  rather than decoration; an **unknown node type recurses into its children**
  rather than being dropped, since ADF gains node types and losing a
  paragraph because it sat in an unfamiliar panel is the worse failure.
- **The default JQL uses `currentUser()`**, so nothing has to be told who you
  are — the Atlassian account id that `reaper`/`pingdom` need is not consulted
  here at all.
- **The buttons are whatever the ticket's own workflow allows.** Jira is asked
  (`GET /issue/{key}/transitions`) and one button is rendered per answer,
  labelled as Jira names it. "Start Progress" and "Close" appear where the
  workflow has them; a project that calls them something else still works. A
  pair of hardcoded buttons would be dead in any project that disagrees. The
  landing status is hover text, so a button named "Done" that moves the ticket
  to "Closed" says so.
- **The key and the transition id are whitelisted, not escaped.** The key is
  interpolated into a URL path and the id into a JSON body — the same stance
  `alerts::validate_alert_id` and `vault_iam` take with ARNs.
- **"No open tickets" and "the reply could not be read" must never look
  alike.** `parse_issue_list` errors on a missing `issues` key and returns an
  empty list for an empty one. Rendering the second as the first is the
  silent-empty failure the forwards.json build check exists to prevent
  elsewhere in this repo.
- **The issue and its transitions are two events**, though one thread makes
  both calls. A token that can read a ticket but not list its transitions is
  an ordinary permissions state and must leave the ticket **readable**, with a
  note where the buttons go — the same reasoning that keeps volumes and
  security groups on separate events in the Details tab.
- **Four error surfaces, deliberately not folded together**: the list's, each
  ticket's, each ticket's *transitions*, and the per-transition outcome. They
  have four independent async writers, and `AlertsWindow` already carries the
  scar of merging two — `ack_summary` is separate from `error` because a
  routine fetch landing seconds later erased a partial-failure banner.
- **The ticket window has exactly ONE scroll area, and nothing inside it may
  set a fixed height.** Both halves are load-bearing, and getting either
  wrong produced the same bug:
  - Without an outer `ScrollArea` wrapping the whole body, everything past
    the window's bottom edge is **clipped and unreachable** — there is no way
    to scroll to it. That is what happened to the comment box: it was visible
    until a comment thread loaded, then pushed off the bottom for good.
  - An inner `ScrollArea` with `max_height(N)` **and**
    `auto_shrink([false, false])` occupies exactly N pixels *always*, empty or
    not. A 240px description plus a 200px thread reserved 440px before the
    header, the fields or the buttons — and since an `egui::Window` sizes to
    its content, that gave the window a floor it could not shrink past, so
    dragging it smaller **snapped straight back**. The two symptoms looked
    unrelated and were one cause.
  - So the description and the comment thread render **inline**. A long one
    scrolls with everything else, which is also what a reader expects: one
    scrollbar, not three.
- **One window per ticket, keyed on the ticket key.** `egui::Id::new(("jira_ticket",
  key))` — *not* the title, which gains the summary the moment the fetch lands
  and would move the window if it were the id. Clicking a ticket that is
  already open calls `ctx.move_to_top` rather than opening a second.
- **A transition with a screen asks first, then sends once.** Jira
  transitions can carry required fields — a change request whose Close wants
  a comment, an ordinary ticket whose Close wants a Resolution — and posting
  the bare `{"transition":{"id":…}}` at one of those is rejected with a 400
  that names nothing the caller anticipated. **There is no two-phase
  transition API**: the screen cannot be opened and then submitted, so
  `expand=transitions.fields` reads it up front, the window renders a prompt,
  and the answers go out in one POST. A transition with no required fields
  stays a single click.
  - **A comment goes under `update.comment[].add.body`; everything else goes
    in `fields`.** The two are not interchangeable — a comment in `fields` is
    rejected, and a resolution in `update` sets nothing.
    `transition_payload` is pure and separate from `do_transition` because a
    wrong answer here is a wrong write to a live ticket.
  - **A dropdown's options come from Jira, never a built-in list.** A
    Resolution's choices are per-project; a hardcoded list would be right on
    one project and wrong on the next. `field_kind` keys on `allowedValues`
    rather than on the schema type, which covers Resolution, priority and
    every custom select without naming any of them.
  - **A chosen option id must be one Jira offered.** Jira accepts any id that
    exists, including one belonging to a different field's options, so an
    unchecked id is a silent wrong write.
  - **Nothing is pre-selected.** A Resolution defaulted to whatever Jira
    listed first is one click from being wrong, and "it was already filled
    in" is how that goes unnoticed. The submit stays disabled until every
    field is answered, so the prompt refuses locally instead of by 400.
  - **A required field this window cannot render disables the button and
    names the field** — user pickers, dates, cascading selects. Guessing at
    one posts a wrong value to a live ticket; a general Jira form renderer is
    a different feature from a ticket viewer.
  - Optional screen fields are dropped. This reproduces a *required* prompt.
- **`@` mentions are picked, never guessed.** Typing `@John Smith` by hand
  posts literal text and tags nobody — a Jira mention is a distinct ADF node
  carrying an **account id**, and nothing about typed text supplies one. So
  the comment box has an `@` dropdown, and only a name **picked** from it
  becomes a real mention.
  - **`picked_mentions` pairs the inserted text with the account id**, and
    `comment_adf_with_mentions` converts exactly those. Anything typed by
    hand stays text: without an account id there is nobody to tag, and
    resolving a typed name loosely would notify the wrong person — the same
    hazard the access-email work already has a scar from.
  - **Ranking is `ticket_participants`: reporter, then commenters (most
    recent first), then assignee**, deduped by account id so someone filling
    two roles appears once at the rank they first earned. An `@` in a comment
    usually answers whoever raised the ticket; an assignee is often you and
    may never have said anything.
  - **A bare `@` costs no request.** It lists the ticket's own people
    immediately, and the reporter is row 0 — so `@` then Enter, which is the
    common case, is two keystrokes. The directory is only queried once
    `MENTION_SEARCH_MIN` (3) characters are typed; below that the same local
    list is filtered.
  - **Matching is per word**, so `@smith` finds "John Smith". A surname is
    typed at least as often as a first name, and a whole-string
    `starts_with` would find nobody.
  - **Keys are consumed *before* the text box is built** — a widget only sees
    events still in the queue when it is added — so Enter picks a name while
    the dropdown is open and inserts a newline when it is not.
  - **The `@` must start a word**, or every email address typed into a
    comment would open the dropdown; and the token stops at whitespace, so
    the popup closes when the name ends rather than swallowing the sentence.
  - **Longest label wins when one mention's text prefixes another's**
    ("@John Smith" vs "@John Smithson"), or the shorter would be tagged and
    the remainder left as stray text.
  - **It scrolls itself into view.** The list is drawn below the comment box,
    which already sits near the bottom of the window, so it opens off-screen
    and would have to be scrolled to by hand — most of the point of a
    dropdown gone. `scroll_into_view` is set when it opens, when the token
    changes and when the highlight moves, and **cleared once used**, so it
    never fights someone deliberately scrolling up to read the ticket while
    the dropdown is open.
  - **The caret is moved past the inserted name, using the id the widget
    reports** (`edit.response.id`) — **not** `Id::new(salt)`. `id_salt` is a
    salt: egui derives the real id from it and the parent `Ui`, so an id
    built from the salt alone addresses nothing and `load_state`/`store_state`
    silently do nothing. Without the move the caret stays where the `@` was
    and the next keystroke lands inside the name just inserted.
  - **A UI string may only use a glyph egui's bundled fonts actually carry**
    — write `->` for an arrow. The four bundled fonts (Ubuntu-Light,
    Hack-Regular, NotoEmoji-Regular, emoji-icon-font) carry nothing from
    Unicode's Arrows block, so every one renders as an empty box. **It is not
    only arrows**: `✓` U+2713 is in none of the four while `✔` U+2714 is in
    two, and the light one drew a box beside every successful Test Alert
    Match until 2026-09-16. Two glyphs one codepoint apart, one of which
    works.
    `no_ui_string_uses_a_glyph_the_default_font_cannot_draw` therefore checks
    every non-ASCII character against a `DRAWABLE` allow-list measured from
    those fonts' cmap, rather than one blocked range — and it **decodes
    `\u{...}` escapes**, because an escape is plain ASCII in the source and
    the old character-only scan could never see one. That is how U+2713 hid:
    neither an arrow nor a character. `·`, `—` and `…` are fine and used widely.
    `no_ui_string_uses_a_glyph_the_default_font_cannot_draw` scans this file
    and fails naming the line, because this shipped three separate times
    before it was pinned: `↻` on the ticket reload button, `↑↓` in the
    mention hint, and `→` between the two ends of every row in the **Port
    Forwards** window — that last one found by a user *after* the first two
    were fixed. Comments are skipped: they are never rendered, and the prose
    in that file uses `→` freely.
  - **The dropdown renders inline, not as a floating `Area`.** A popup inside
    a window inside a scroll area is where egui z-order and clipping bugs
    live, and this window has already cost one layout bug.
  - A deactivated account or an `app` (bot) account is dropped from the
    results: neither is worth one of five slots, and a deactivated one cannot
    be notified at all.
- **Comments read and post; `comment_adf` is the load-bearing half.** v3
  rejects a plain string body, so typed text has to be built into an ADF
  document — the inverse of `description_text`, and tested as a round trip
  because if the two disagree, what you typed is not what the ticket shows.
  - **A blank line is a paragraph; a single newline is a `hardBreak`.** That
    is what Enter and Shift+Enter do in Jira's own editor. Mapping every
    newline to a paragraph — which the first version did — turns each line
    break the author typed into a blank line, and the round-trip test is what
    caught it.
  - **Built with `serde_json`, never `format!`.** This is arbitrary user text
    going into a JSON request body; a quote or a backslash written into a
    hand-built string breaks out of it.
    `a_comment_body_cannot_break_out_of_its_json` pins that.
  - **A failed post keeps the draft**, and the draft is cleared only once the
    post is known to have landed. Losing what someone wrote is the worst
    outcome here.
  - **Only the button posts; Enter inserts a newline.** A comment is visible
    to the whole team and must not be one stray keystroke away. The button
    disables while in flight so it cannot be double-sent.
  - The thread is fetched on its own event, like transitions, so a thread
    that will not load leaves the ticket readable.
- **Editing a description can destroy content, so it asks first.** What the
  window shows is `description_text`'s **flattened** rendering of ADF, and
  saving that back **replaces the whole document** — a table, a code block, a
  list, a bold word: gone, on a live ticket, with no undo in this app.
  `adf_is_plain` is the guard and `rich_adf_parts` names what would go, so the
  warning reads "contains a table, formatted text" rather than "3 unsupported
  nodes". A plain description — the common case — edits with no friction; a
  rich one needs a separate tick before Save enables. **Never quietly save
  over formatting.**
- **An edit carries the mentions the text already had.** `adf_mentions` pulls
  `("@John Smith", accountId)` out of the original document and
  `comment_adf_with_mentions` re-emits them, because a flattened mention is
  just the characters `@John Smith` — saving without carrying the ids
  silently un-tags everyone the text named. A `mention` therefore counts as
  *plain*: it survives the round trip, unlike a `mark`.
- **Comment editing is offered only on your own comments**, decided by
  `author_id` against `/myself` (read once per session, cached in `jira_me`).
  If that call fails, **no comment offers editing** — without knowing who you
  are, "is this mine" has no answer worth acting on. Jira still decides
  permission; the client-side check only avoids showing a button that can
  only 403.
- **The editors close on a successful save, never on submit.** Closing on
  submit loses the text when the save fails, which is the same rule the
  comment draft already follows.
- **One `mention_text_box` serves all three boxes** — new comment, description
  editor, comment editor — so the key handling, the caret rules and the
  dropdown cannot drift between them. `MentionPopup.target` says which box the
  single open dropdown belongs to; without it the list renders under whichever
  box drew last.
- **`request_with_method` exists only for `PUT`.** The edit endpoints need it;
  everything else about the call is identical, so there is still exactly one
  place credentials reach curl.
- **The due date is a calendar date and is never timezone-converted.**
  `duedate` has no time and no offset; putting it through `local_time` shifts
  the day for anyone not on UTC, so a ticket due the 1st reads as the 31st.
  `due_label` renders the date Jira stated and shows an unparseable value
  verbatim. `due_state` takes `today` as a parameter so the boundaries are
  testable without freezing a clock, and **a ticket in the `done` category is
  never overdue** — it is finished, not late, and colouring the one row
  needing no attention red is noise. Only overdue and due-today are coloured;
  colouring future dates too would leave nothing standing out.
- **The due date is editable, and blank means CLEAR.** An **Edit** button
  beside the Due row opens a `YYYY-MM-DD` box with Save / Clear / Cancel;
  `jira::update_due` sends `fields.duedate`, and `None` goes out as an
  explicit JSON `null`, because omitting the field leaves the date alone —
  the two cases must not be able to share a code path by accident.
  - **`parse_due_entry` refuses locally, as it is typed**, and Save stays
    disabled until it parses. A `ValidationError` arrives seconds later out
    of a subprocess and names Jira's field rather than the box the date was
    typed into — the same reasoning `check_capacity` follows for ASG
    capacity.
  - **Lenient in, canonical out.** `2026-9-1` is what somebody types and
    `2026-09-01` is what Jira is sent.
  - **The year is bounded (1970–2999).** `%Y` will happily take `20266`, and
    a due date eighteen thousand years out is a wrong write to a live ticket
    that nothing else here would question.
  - **`start_jira_save_due` parses again** rather than trusting the render.
    The disabled button is a courtesy; this is the one place the value
    reaches a live ticket, and it refuses standing alone — the stance
    `terminate_instance` and `request_asg_capacity` take for the destructive
    writes in this app.
  - **An empty box is a real edit, so a button says so.** Nobody discovers
    that by emptying a field to see what happens, which is why **Clear**
    exists beside Save and is enabled only on a ticket that has a date.
  - **The editor seeds with the date the ticket already has**, so the common
    edit — moving it a few days — is a keystroke rather than typing a date
    out.
  - It reuses `JiraEvent::Edited`, so a save closes the editor only on
    success and the reload that follows is the description editor's, already
    written. `DueEdit` is deliberately **not** a `TextEditState`: there are no
    mentions in a date and nothing about one can be lost in a round trip, so
    two of that struct's four fields would be permanently dead here.
- **Open in Jira opens the browser, and only where there is one to open.**
  `jira::browse_url` turns the resolved API base back into `https://<site>/
  browse/<KEY>` — a button in the ticket window's header and a right-click
  entry on the key in the list. It goes through `open_in_browser`, the
  default browser, like every other link this app opens.
  - **`None` for the cloud-id gateway form.** With no `jira.base_url`
    configured the API base resolves to
    `https://api.atlassian.com/ex/jira/<cloud_id>/rest/api/3`, which is an
    OAuth-authenticated API endpoint and not a page: a `/browse/` link built
    on it is perfectly well-formed and lands nowhere. The entry is **hidden**
    rather than greyed out — a disabled button invites a question whose
    answer is a config field nobody looking at that window can see, and the
    startup line already names the resolved site.
  - The key is upper-cased and then **whitelisted**, not escaped: it goes
    into a URL path, the same stance `validate_issue_key` takes everywhere
    else.
- **A failed call now carries the API's own explanation.** `atlassian_http`
  preferred stderr whenever it was non-empty, and curl writes
  `(22) The requested URL returned error: 400` there every time — so the
  `--fail-with-body` payload, which for Jira says exactly which field was
  required, was discarded on every failed call. The body leads the detail
  now, with curl's status after it.
- **A transition has no confirmation dialog** — it is your own ticket and the
  move is reversible from the same button row. What guards it is `in_flight`,
  which disables the row so a double-click cannot fire two moves. On success
  the ticket **and** the list are re-read: the status changed, and so did the
  set of legal next moves.
- **Opened / Closed are exclusive, and Opened is the launch state.** Mixing
  finished and outstanding work in one list is what the toggle exists to
  avoid, so it is a `TicketScope`, not two checkboxes. Session state, never
  persisted — a window left on Closed months ago must not be what greets you.
  Switching scope clears the rows before refetching: the rows on screen belong
  to the other list, and showing them under the new heading misreports them.
- **Closed looks back a day window, default 30, editable in the header.**
  `parse_days` **whitelists** the input (1–3650) because it is interpolated
  straight into a JQL clause — the same stance `validate_issue_key` takes with
  a URL path. `applied_days` moves only on Go/Enter, so the rows on screen are
  always labelled with the window that actually produced them rather than with
  whatever is half-typed in the box.
- **The closed window is not simply `resolved >= -Nd`.** `resolved` is null on
  any ticket closed *without* a resolution — ordinary in workflows that do not
  use them — so that clause alone drops those tickets from the list entirely
  rather than mis-ordering them. The real clause ORs in
  `resolved IS EMPTY AND updated >= -Nd`, and the sort falls back the same way
  (`ORDER BY resolved DESC, updated DESC`).
- **There is no single Jira field for "when was this closed".**
  `closed_stamp` prefers `resolutiondate` and falls back to
  `statuscategorychangedate` (when the ticket last entered its current status
  category, which for a closed ticket is when it closed). Either alone is
  wrong for one kind of project.
- **The Due column swaps for Closed in the closed view**, rather than an
  eighth column being added. A due date on a finished ticket is dead weight
  exactly where the closed date is wanted, and `due_state` already refuses to
  call a done ticket overdue.
- **The empty closed list names the window it searched** — otherwise "no
  tickets" reads as "you have closed nothing, ever" rather than "nothing in
  the last 30 days".
#### The badge: the number is open tickets, the amber is unread

The **Jira Tickets** button reads `Jira Tickets (3)` — the count of open
tickets, from `jira_open_count`, via `jira_button_label` — and fills amber
while anything has changed since you last looked at it.

**The number used to be the unread count.** The two answer different
questions — "how much is on me" and "has any of it moved" — and the button
was showing the second while its label claimed the first, so three open
tickets with nothing new on them read as a bare `Jira Tickets`. The unread
signal did not go anywhere: it is the fill, which cannot be skimmed past the
way a changed digit can, and the hover carries both numbers.
`the_jira_button_label_is_fed_the_open_count` scans the call site, because the
two bindings are a line apart and restoring the old one would look like a
tidy-up.

**It shows its number even at zero**, unlike the Alerts badge beside it. "No
open tickets" is a fact somebody wants at a glance; "no alerts are ringing" is
the ordinary state of the world and needs no badge.

- **What "unread" detects.** `unread_keys` is pure over the rows and the seen
  store: a ticket is unread when its **status moved**, its **`updated` stamp
  moved**, or it has **no record at all**. The list search already returns
  both fields, so this costs **no extra API calls** — which is the whole
  reason it is defined this way. A comment always bumps `updated`, so every
  case it is meant to catch is caught; so does a label edit, which is why the
  list marker reads **`new`** (something changed) rather than "new comment".
- **The ticket window is where it becomes exact.** The comments are fetched
  there anyway, so it says `2 new comments, status: To Do -> In Progress`,
  built from `seen_before` — the record captured **before** opening
  overwrites it.
- **A ticket with no record is unread**, because a newly assigned ticket is
  the thing most worth being told about. The exception is the **first ever
  run**: with an empty store every ticket is unread, which is true and
  useless, so the first poll **baselines** silently and sets
  `jira_seen_baselined`.
- **Read is recorded on a successful fetch, not on opening the window.** A
  failed read would otherwise eat the notification silently.
- **A closed ticket's record is dropped**, which bounds the store to roughly
  your open-ticket count — it lives in `config.ini` and would otherwise gain
  an entry per ticket ever opened. A *reopened* ticket then has no record and
  reads as unread, which is right. **`prune_closed` is guarded on
  truncation**: the open search is capped at 50, so when the cap is hit,
  absence from the list is not evidence a ticket closed — it may be row 51,
  and pruning would make it announce itself the moment it surfaced.
  `prune_seen` is the age backstop (180 days) for tickets that left the list
  another way, such as being reassigned.
- **The background poll runs every minute (`JIRA_BADGE_POLL`) and polls
  BEFORE its first sleep.** It used to sleep five minutes first, so the
  button read `Jira Tickets (0)` for the first five minutes of every run —
  and `0` is not "we have not asked yet", it is an assertion that nothing is
  on you. Clicking the button was the only thing that corrected it, which
  made the badge useless exactly where it was meant to save the click.
  `start_alerts_badge_poll` had the same shape for the same reason.
  - **`JIRA_BADGE_POLL` is deliberately not `JIRA_REFRESH_SECS`.** That one
    paces the *open* window's auto-refresh, where the list is on screen and a
    Refresh button is right there, and five minutes is still right for it.
    This one is the only thing keeping a number on a button somebody is
    glancing at, and a five-minute-old count reads as a wrong count rather
    than an old one.
  - **It is started from the first `update`, not from `App::new`.** That is
    where a real `egui::Context` exists, and without one the thread delivers
    a count and never wakes the UI to draw it — egui only draws when
    something happens. `App::new` decides whether it is *due* (the gate
    passes) and `jira_badge_poll_started` makes the start idempotent.
- **It steps aside while the window is open** (a shared `AtomicBool`),
  because the window's own auto-refresh already polls and running both
  doubles the traffic for one answer. It polls the **Open** scope only —
  unread on a closed ticket is meaningless. DEBUG heartbeat per tick, so "the
  thread never started" and "nothing changed" stay distinguishable, which is
  the lesson both the reaper and pingdom watchers carry.
- **A filled button, not coloured text.** In a row of identically-shaped grey
  buttons a few coloured characters are easy to skim past, and a notification
  cannot have that failure mode. **Amber, not red** — red means "a thing
  failed" everywhere else in this app, and a new comment is not a failure.

- **Auto-refresh is five minutes, not ten seconds.** An unacknowledged page is
  time-critical; a ticket list is not. It runs only while the window is open,
  the `loading` flag makes a tick that lands mid-search a skip rather than a
  queued request, and the window calls `request_repaint_after` for the
  remainder — egui only redraws when something happens, so a timer merely
  *checked* at render fires whenever the next frame happens to occur. That is
  the mistake the tunnel status banner already made and fixed.
- **Colour is keyed on `statusCategory`, never the status name.** Names are
  per-workflow free text ("Closed", "Resolved", "Shipped"); the category is
  one of three fixed values, so matching the name would colour correctly in
  one project and wrongly in the next.
- **The Logs tab trace opens for *either* feature.** It records every
  Atlassian call, so gating it on `alerts` alone hid the ticket calls from a
  user opted into `jira` and not `alerts` — the shipped state of both lists,
  and therefore the exact state anyone debugging the ticket list is in. The
  checkbox is labelled **Jira API** rather than "Jira Alerts" for the same
  reason.
- **The search box takes a key and nothing else.** Free-text search across
  summaries is deliberately absent: it is a second search mode with its own
  result list, not a variation on opening a ticket. Non-key input gets an
  inline hint rather than a request.
- **`jira.allowed_users` ships empty**, like `alerts` — the button is hidden
  until an admin opts users in, and on this tree that means **you will not see
  it until you add your OS username** (or `"*"`) to `assets/features.json` and
  rebuild. Not because the feature is dangerous — it reads and moves *your
  own* tickets, and `Features::jira_visible_for` already hides it wherever
  credentials do not resolve — but because a button onto a live ticket system
  is an opt-in on the same terms as everything else in that file.
  `Features::default()` is empty too, so a features.json nobody can parse
  hands out no button either.
- **A missing button names the gate that closed it** (`jira_gate_report`,
  pure and tested) — off the allow-list, no credentials, or **no site** —
  and `jira=` is on the startup `gates:` line beside `alerts=`. The site
  counts toward the gate: a visible button that cannot reach anything is
  worse than an absent one. "The button is not there" is not a diagnosis — reaper had three
  dark states that all wrote nothing and telling them apart took five rounds
  of guessing. The report never carries the address or the token: the app log
  gets pasted into tickets.
- **Nothing here is persisted.** Open windows, the search box, the list and
  the Auto tick are all session state; there are no new `config.ini` keys.

### Open in VS Code (right-click) — how the wrong login sneaks back in

`src/ssh_config.rs` writes a managed Host block into the quarantined
`config.d/ec2-manager` include and launches `code --remote ssh-remote+<alias>`.
Four things keep the connection on the login the user actually picked; each
was a real "it connects as ec2-user and gets permission denied" bug:

- **The alias carries the login** — `<name>-<user>-<instance-id>`, built by
  `managed_alias`. VS Code keys a remote window on the alias alone (recent
  hosts, its server install, cached connection details), so one alias reused
  for two logins lets the earlier session's user resurface. One alias per
  (instance, user).
- **`compose_managed_file` replaces by (HostName, User), not by alias**, so a
  renamed instance collapses into one entry, a *different* login on the same
  box keeps its own entry, and a block written before the alias carried the
  user is dropped. That last rule is what clears the stale entry left by
  earlier versions — without it the old alias lingers and stays clickable.
- **The `Include` must precede every Host/Match block.** ssh keeps the *first*
  value it obtains for each keyword, so an include sitting under a `Host *`
  that sets `User` never gets to set the login, no matter how correct the
  managed block is. `compose_config_with_include` hoists an existing include
  rather than assuming that "present somewhere" is good enough. It returns
  `None` when nothing needs moving, and is idempotent.
- **The dialog's "Open folder" follows the SSH user** while it is still that
  login's default home (`default_remote_dir`/`remote_dir_owner` in the GUI),
  and warns when it names someone else's. Editing only the user field and
  launching into `/home/ec2-user` is its own permission-denied, distinct from
  the ssh one. Only `ec2-user` has a local `/home/ec2-user`; every account the
  Bastion New User script creates lives at `/efs/home/<user>` on the shared
  mount, so that is the default for any other login. The box stays editable
  and a hand-typed path stops tracking the user field.

**The pem, the login and the "don't ask again" opt-out are cached per
(account, `MMODAL_ENV`)**, not per account — `AppConfig::vscode_key`, the same
`<id>.<ENV>` shape as `bastion_key`, upper-cased because the tag is free text.
Resolution layers instance → environment → account, so an environment with no
override still inherits the account-wide value the Settings dialog writes
(that dialog is deliberately account-level and passes an empty env).

The opt-out is the one thing that does **not** fall back to the account entry
when the instance carries an environment: opting out of the prompt for DEV1
must not silently opt out of DEV2, whose key and login differ. An untagged
instance keys on the bare profile id, which is also what older builds wrote,
so an existing opt-out keeps working there. The Settings dialog's "Ask which
key to use again" checkbox is the only in-app way to undo one —
`clear_vscode_prompt_suppression` drops the account key and every `<id>.<ENV>`
key under it.

**Launch with `code --folder-uri vscode-remote://ssh-remote+<alias><path>`,
never `code --remote ssh-remote+<alias> <path>`.** The positional form leaves
VS Code to guess whether the path is a file or a folder, and it cannot stat a
remote path to find out; the guess lands on "file", the window comes up
connected but empty — the "Open Folder / Clone Repository" buttons — and the
folder is silently dropped. `remote_folder_uri` builds the explicit form and
percent-encodes the path, since Open folder is a free-text field.

The folder in that URI **is** the workspace root: VS Code opens with the
Explorer rooted there. A path that does not exist (or that the login cannot
read) still opens the window, just with an error instead of a tree, which is
why the wrong-owner warning is worth having.

Unrelated but easy to misread as a failure: Remote-SSH asks "Select the
platform of the remote host" once per alias it has never seen, and stores the
answer in the user's `remote.SSH.remotePlatform` setting. Since the alias now
carries the login, that prompt appears once per (instance, user) rather than
once per instance. It does not affect which folder opens.

Prefill precedence also matters: a user saved for the account wins over one
scraped from the ssh config, because `scan()` sees our own managed blocks and
an older session's login would otherwise keep re-suggesting itself.

The pem dropdowns render `config.sorted_pem_library()` (alphabetical by
filename, path as tiebreak; storage order untouched) through
`pem_library_combo_items()`, shared by the launch dialog and Settings so the
two cannot drift. Rows are labelled by `pem_row_labels()`: the filename
alone, or the **full path** when another key in the library shares that
filename (compared case-insensitively) — two rows reading `bastion.pem`
identify neither, and a hover tooltip is not an answer. **`ScrollBarVisibility::AlwaysVisible` on its own shows
nothing** — two egui details defeat it, and both are load-bearing:

- `ComboBox::show_ui` wraps its contents in a `ScrollArea` of its own, capped
  at `spacing.combo_height` (200). A taller scroll area nested inside gets
  clipped by it, and the inner bar is drawn past the bottom edge where you
  have to scroll to find it. Callers pass `.height(PEM_COMBO_POPUP_H)`, kept
  well above `PEM_LIST_H`, so the outer one never has anything to scroll.
- The default `ScrollStyle` is `floating()`, whose `dormant_handle_opacity`
  and `dormant_background_opacity` are both `0.0` — the bar exists but is
  fully transparent until hovered. `ScrollStyle::solid()` is opaque
  (`handle_opacity` is hard-coded to 1.0 for non-floating bars) and reserves
  its own width.

### Port forwards (Open in VS Code)

`src/forwards.rs` turns the compiled-in `assets/forwards.json` plus the
machine's hosts file into the `LocalForward` lines in the managed Host block.
Environments key on the `MMODAL_ENV` tag, like everything else.

- **The hosts file is read, never written.** Verified 2026-08-06: an
  unelevated process is denied write access to
  `C:\Windows\System32\drivers\etc\hosts`, most corporate users are not local
  admins, and programmatic writes to that path are EDR-flagged behaviour —
  expensive for an app with a CrowdStrike quarantine in its history. The path
  is configurable (`forwards_hosts_file` in config.ini) so a user can point at
  whatever copy they keep.
- **Matching is by endpoint, never by comment.** Which endpoints belong to an
  environment comes from forwards.json; the hosts file is searched by DNS name
  wherever that name appears. Plenty of hosts files are a bare list of
  `IP name` lines with no section comments at all, and those users must get
  the same result as the ones who annotate. A section comment is only ever
  *additive*: an entry under `# AUCT` that forwards.json does not declare is
  offered too, since the user has said it belongs there.
- **Where the user's hosts file resolves a name, the forward binds that IP**
  (`ForwardSource::HostsIp`), not the one in forwards.json. That is what lets
  an existing setup work untouched, and it closes a hazard: if forwards.json
  names an IP the user already points a *different* name at, binding it would
  silently hijack theirs.
- A name mapped to two different addresses uses the first, as the file itself
  resolves, and logs a warning — a stale line above the live one would
  otherwise bind an address the machine does not resolve the name to, which
  looks exactly like a broken tunnel.
- `parse_hosts` tolerates `IP:port name:port`, and such a port beats the name
  rules. The system hosts file cannot carry one (Windows' DNS client rejects
  the line), so this only applies to a private endpoint list a user points at
  via `forwards_hosts_file`. In the normal case ports come from `port_rules`.
- **A missing hosts entry is not a failure.** The tunnel resolves its remote
  name on the bastion, so it works addressed by IP; the hosts entry only lets
  the user type the name in a browser. Those rows are flagged and
  `hosts_snippet` offers the lines to paste.
- **`port_rules` are first-match-wins** — documented, not incidental. A name
  like `kafka-postgres-proxy` takes the port of whichever rule is listed
  first. Do not sort that list.
- **A malformed forwards.json yields no forwards, never an error.** Forwards
  are a convenience; a bad config must not block a VS Code launch.
- Section headers in a hosts file are comments whose text is a **single
  word** (`# AUCT`). Real hosts files are full of prose comments and none of
  them should become a phantom environment.
- Unticked forwards persist per environment as the set of **disabled** names
  (`forwards_disabled.<id>.<ENV>`), so a forward added to forwards.json later
  arrives switched on rather than silently absent.
- `ServerAliveInterval 30` is in every managed block: an SSM tunnel carrying
  an idle forward gets dropped without keepalives.

#### The forwards.json build check

**`build.rs` fails the build when `assets/forwards.json` declares no port
forwards**, and names what is wrong. `validate_forwards` runs
`forwards_check::check_forwards_json`, a file `include!`d by build.rs *and*
compiled into the library — which is where its tests live, since a build
script's own `#[cfg(test)]` code is never run.

- **It exists because the runtime is fail-soft on purpose.** `ForwardsConfig::parse`
  yields no forwards rather than an error, so a bad config can never block a VS
  Code launch. The price is that every mistake in that file is silent: a stray
  comma, `"port": "8443"` written as a string, `"Port"` capitalised (serde drops
  an unknown key without a word), or an `environments` block nobody filled in
  all produce one indistinguishable result — an empty Port Forwards window,
  ports the app never binds, and nothing said. Nothing on the running side can
  tell that apart from a site that genuinely has no forwards, so the question
  moved to the one place that can still shout.
- **It checks shape as well as emptiness**: unknown keys at every level (`_`
  prefixed ones are documentation — `_comment` and `_example_environments` are
  load-bearing prose), an `ip` that is not an IP address, a `host` carrying
  whitespace or a `:port`, and any port that is not a number in 1–65535.
  A quoted port matters more than it looks: serde fails the *whole file* on it,
  so one typo takes every other environment down with it.
- **`ALLOW_NO_FORWARDS=1` bypasses the empty case only.** Shape errors stay
  fatal either way — the variable is for a developer with no endpoints to
  declare, not for a file that is wrong. `./scripts/build_binaries.sh test` is
  that mode as a build target: host-native, the variable exported for you, and
  three warning lines plus a tagged completion message, because what it
  produces is indistinguishable from a real build until someone opens Port
  Forwards and finds it empty. Do not release one.
- **The shipped file declares nothing**, so this tree needs the bypass until
  real environments are filled in. `the_bundled_forwards_file_passes_the_build_time_check`
  runs the same check with `require_forwards: false`, so the shipped file's
  *shape* is still guarded by the test suite.

#### The still-the-template check (accounts.json / features.json)

`src/defaults_check.rs` is the same arrangement as `forwards_check` — one file
`include!`d by build.rs *and* compiled into the library, which is where its
tests live — asking the third version of the same question: **not "is this
file well-formed" but "has anyone actually filled it in".**

- **It is the only one of the three checks a correctly-shaped file can fail.**
  build.rs's own `accounts.json` / `features.json` validators check that every
  required field is present with the right type, and the shipped template
  passes both, because it is well-formed on purpose. So the build that comes
  out is valid, runs, and is wrong in the one way nothing downstream can
  notice: three AWS accounts that do not exist, a git host called
  `github.YOUR-ENTERPRISE.com`, and an access-email path whose only permitted
  mail domain is `test.com`. Each of those fails later, somewhere else, as
  something else — an empty inventory reads exactly like an account you have
  no access to.
- **`validate_not_template` runs last**, after both shape validators, so a
  file that is malformed or missing a field is reported by the check that
  knows what to do about it. For the same reason `check_accounts_json` /
  `check_features_json` return **no** problems for input they cannot parse:
  offering "fill in your accounts" as the remedy for a stray comma is worse
  than staying quiet.
- **Placeholders are matched case-insensitively against every string**
  (`YOUR-COMPANY`, `YOUR-ENTERPRISE`, `example.com`…), recursively, so a
  template value is caught wherever it was copied to and the report names its
  dotted path. Two values that read as perfectly real are named **by value**
  instead — the shipped `test.com` / `test2.com` mail domains and the
  all-zeros `encrypt_template_guid` — because nothing about their shape says
  placeholder.
- **`_`-prefixed keys are documentation, exactly as in `forwards_check`.**
  Most of features.json by volume is `_*_comment` prose, and that prose names
  example hosts and example domains deliberately. Reading it as configuration
  would make the check impossible to satisfy.
- **A section nobody can reach is skipped**, and this is what stops the check
  becoming a nuisance: `personal_scripts` is only examined once its
  `allowed_users` names somebody, and `access_email` only while `enabled` is
  true. The binary hands that text to no one, so holding a build up over it
  would force a site to configure a feature it deliberately left switched off.
  Both gates live in the same file the check does, so arming a feature and
  checking it are one rebuild.
- **The bypass is `ALLOW_NO_FORWARDS=1`, shared with the forwards check** and
  set by `./scripts/build_binaries.sh test`. The name is now wider than it
  reads; one variable is deliberate, since the three checks ask the same
  question about three files and a developer on an unconfigured tree wants
  past all of them or none. It waives *only* "still the default" — every
  shape problem stays fatal.
- **There is no test asserting the shipped files are still the template.**
  It would be true today and would have to be deleted the moment real values
  land, and the build itself already asserts it: this tree does not compile
  without the bypass.

### Background port-forward tunnels

`src/tunnel.rs` runs one hidden `ssh` per environment (`CREATE_NO_WINDOW`),
holding that environment's forwards open independently of VS Code. The **Port
Forwards** button (left of Close All) opens the window that manages them. On
by default per environment; the opt-*out* is stored (`forward_ports_off.<id>.<ENV>`).

- **The tunnel owns the forwards, so the managed block carries none** while it
  is on. Both would bind the same ports and whichever connected second would
  fail on every one, decided by timing. Switching the tunnel off for an
  environment puts the `LocalForward` lines back in that block.
- **Every environment's tunnel runs at once**, so two environments claiming
  the same local `ip:port` is a hard conflict. `forwards::collisions` finds it
  at startup and the clashing forward is dropped from the later environment —
  with `ExitOnForwardFailure=yes` the failed bind would otherwise kill that
  whole tunnel, invisibly.
- **`ExitOnForwardFailure=yes` is deliberate.** The window is hidden, so a
  half-forwarded session that keeps running looks exactly like a working one
  until something fails to connect much later.
- **An unauthorized account is not an error, it is a wait.** `start_port_tunnel`
  refuses to spawn without `AuthStatus::Ok` (a hidden process dying on a
  credentials error is invisible), and `poll_port_tunnels` starts it the moment
  the account is authorized — the user does not have to return to the window.
  The poll only logs when a reason *changes*, so a permanently unauthorized
  environment does not fill the log.
- **stderr is captured** (bounded to 50 lines) and `Drop` kills the child.
  Both are load-bearing for an invisible process: nothing else explains why a
  tunnel died, and an ssh session outliving the app is one the user cannot
  find. The GUI also calls `stop_all_port_tunnels` on close.
- **There is no remote shell** (`ssh -N`). A shell only adds a `TMOUT` that
  logs an idle session out however healthy the connection is, and a stdin
  that anything written lands in. `ServerAliveInterval=30` keeps the
  transport up and `poll_port_tunnels` restarts whatever dies — both work on
  a session with nothing to keep busy. (An earlier version held a shell open
  with a newline every 60s; `-N` removes the thing that defended against.)
- **A tunnel that was up and drops is logged at error level** and recorded in
  `tunnel_failures` with a count. The record survives the restart on purpose:
  a session that drops and recovers inside the 15s poll would otherwise leave
  no trace on screen, and these processes are invisible.

### Port Forwards: the Login dialog, and bastion failover

**The Setup button is on every row, not only broken ones.** The case it
exists for is a setup that worked and stopped — a terminated bastion, a
deleted login, a rotated key — which looks identical to a working row until
the tunnel dies.

- **It writes the keys everything else reads**, via
  `AppConfig::set_port_forward_login`: the pem and login are what Open in VS
  Code resolves, and the bastions are the pair the Scripts dialogs share.
  Changing the primary re-aims Bastion New User, Bastion User Delete and
  Vault IAM, which is why that change is logged at warn and stated in the
  dialog. An empty secondary is stored as empty, never refused — plenty of
  environments have one box.
- **Under WSL the tunnel runs the Windows ssh client** (`src/wsl.rs`). WSL2
  has its own network namespace, so `ssh -L 127.200.20.4:443 …` started by
  the Linux client binds *WSL's* loopback and no Windows browser can reach
  it. WSL2's localhost forwarding only mirrors `127.0.0.1`, never the
  distinct `127.200.x` addresses the forwards rely on to give each service
  its own name. The failure looks exactly like success from inside the app —
  process alive, binds succeeded, nothing ever arrives, so not even stderr.
  - The Windows client cannot use the managed block: it holds WSL paths and
    lives where that client does not look. So a second copy is written with
    the pem translated to `C:\…` and handed over with **`-F`**, which also
    leaves the user's hand-maintained Windows ssh config alone.
  - **Credentials need no bridging**: `wsl_setup` symlinks the WSL AWS
    directory to the Windows one, so the `aws ssm start-session` in the
    ProxyCommand authenticates either side. `ProxyCommand` names bare `aws`,
    which the Windows client resolves on the Windows PATH.
  - **A key on the WSL filesystem is warned about, not blocked.** Windows
    OpenSSH refuses a private key whose permissions it cannot vouch for, and
    a file reached over `\\wsl.localhost` does not present the ownership it
    wants. `pem_is_windows_native` drives that warning; a key under
    `/mnt/<drive>/…` avoids the question.
- **Each row has a scrollable "session output" pane** showing the hidden
  ssh process's stderr **live**, not only once it dies. This is the one
  place a specific failure mode is visible: every local bind succeeds — so
  the session is up, the status is green, and nothing looks wrong — while
  every *remote* dial is refused, because ssh only connects `host:port` on
  the bastion when a forward is actually used. ssh reports that as
  `channel N: open failed: connect failed: …` on stderr and nowhere else.
  `tunnel_stderr` keeps the last session's output after it dies, since the
  `Tunnel` (and its buffer) is dropped at that point. The pane sets
  `ScrollStyle::solid()` and `AlwaysVisible` for the reason recorded under
  the pem dropdown: the default floating bar has `dormant_*_opacity` of
  0.0, so it is invisible until hovered and the pane reads as unscrollable.
- **`src/probe.rs` verifies a forward end to end.** Surviving
  `TUNNEL_PROVEN_AFTER` proves ssh **bound** the local ports; it proves
  nothing about the far side, because ssh only opens the remote connection
  when a forward is first *used*. So a listener can sit there looking healthy
  and fail the moment a browser hits it. One `curl` through the tunnel
  settles it, and the row then says `verified` or `nothing answering through
  it` rather than implying either.
  - **The endpoint is the environment's `vault_addr`**, and an environment
    without one is `Skipped`, not failed — the check is opt-in by
    configuration. Vault must also be among that environment's forwards, or
    the request would leave via the machine's own network and "verify"
    something this tunnel has nothing to do with.
  - **Reaching the server is the test, not the reply.** Vault answers
    `/v1/sys/health` with 429/472/501/503 when standby, DR, uninitialised or
    sealed — all working forwards. Even a TLS complaint proves bytes crossed.
    Only a connect failure or timeout means `Unreachable`. `-k` is set
    because this is reachability, not authentication.
  - **`--resolve` pins the name to the local bind**, so the probe works with
    no hosts entry (most users have none) while keeping the hostname in the
    URL for SNI and `Host`.
  - **curl failing is `Inconclusive`, never `Unreachable`.** Reporting "not
    forwarded" because curl is missing would send someone to debug a healthy
    tunnel.
  - Runs **once per session**, cleared whenever the tunnel is replaced, so a
    restart or failover re-verifies. It is a `curl` per tunnel lifetime, not
    per poll.
- **A bastion dropdown with exactly one candidate selects it**
  (`sole_bastion_candidate`). It counts candidates *after* the dropdown's own
  filter via the shared `bastion_candidates`, or it would pick something the
  list does not show. It only fills an **empty** field — a saved selection,
  including a stale one, is left alone, since silently replacing a terminated
  bastion hides what the dialog flags. The secondary excludes the primary
  from its pool: an environment with one bastion gets a primary and no
  failover, which is the correct answer.
- **The "all forwarding" toolbar line is green and transient.**
  `ScriptState` gained an `Ok` variant (solid green, no flash) because the
  healthy state was being drawn in the flashing yellow of work in progress,
  so a tunnel up for minutes read as one hanging for minutes. It then hides
  itself after `TUNNEL_OK_BANNER` (60s): a permanent banner announcing that
  things work is noise on a bar whose job is to carry problems. It shows
  again on recovery, which is what `tunnel_ok_since` being cleared on any
  failure buys. Expiry is judged **at render**, not in
  `refresh_tunnel_status` — that only runs on the 15s poll, so the banner
  would overstay by up to that long — and the toolbar requests a repaint at
  the expiry instant rather than waiting for something else to redraw.
  `has_clearable_status` still counts only `Failed`, so the green line has
  no ✖: it is not something to dismiss.
- **The tunnel can never stop to ask a question**
  (`StrictHostKeyChecking=accept-new`, `BatchMode=yes`). It is spawned with
  `CREATE_NO_WINDOW` and a null stdin, so a prompt is a *hang*, not a
  failure. Every instance id is a new host name, so the first connection to
  one hits ssh's default `ask` and stops dead on "The authenticity of host …
  can't be established" with nobody to type yes — sitting alive,
  authenticated to nothing, binding nothing, writing nothing. From outside
  that is indistinguishable from a healthy tunnel, and it is what made a
  whole afternoon's forwarding silently do nothing while the window reported
  `up 2m · 9 forward(s)`. Running the same command by hand works precisely
  because a console can answer. **`accept-new`, never `no`:** an unknown
  host is trusted on first sight, as an interactive user would, but a
  *changed* key is still refused.
- **"Working" is answered by `Tunnel::is_bound`, not by process liveness.**
  A session behind the SSM `ProxyCommand` will sit alive indefinitely
  without ever finishing its connection — binding nothing, writing nothing,
  exiting never — and `is_running`, uptime and `ExitOnForwardFailure` all
  report that as healthy. Only asking the listener distinguishes it, so the
  poll TCP-connects to the first forward's own bind. Refused means not
  bound; accepted (even if ssh then closes it because the *remote* dial
  failed) means ssh is listening, which is the question. A tunnel alive past
  `TUNNEL_PROVEN_AFTER` with nothing bound now reads **"not connected —
  alive 2m but no ports bound"** in red, where it used to claim to be
  forwarding.
- **A session alive with nothing bound is REPLACED, not only reported.**
  Until 2026-09-29 the poll's alive branch warned once and `continue`d, so
  the retry existed only for a process that *exited* — and a session that
  hung without exiting sat there for as long as the app was open. Seen as
  `alive 23h 57m but no ports bound` on two environments at once: the first
  sessions dropped together with `Connection corrupted` when the day-old
  token behind them expired, the poll restarted both inside the same 15s
  window with that dead token, and the replacements hung. `fed up` could
  not help — the credentials watcher never touches `port_tunnels`, and
  `start_port_tunnel` leaves a running process with the same signature
  alone. Only a manual Stop/Start got them back.
  - **`tunnel::is_stale` is the rule, pure and tested**: unbound, past the
    proof window, and older than `stale_wait(prior kills)`. `STALE_BASE_WAIT`
    (60s) is above the 30s young-death window, so a stale kill can never
    read as a verdict about the bastion.
  - **The wait doubles per replacement, capped at `STALE_MAX_WAIT`
    (15 min)**, and `tunnel_stale_kills` is cleared the moment a session
    binds. A dead token therefore costs one `aws ssm start-session` per
    quarter hour rather than one a minute, and the row comes back on its
    own once the token is renewed — instead of "still retrying" meaning
    "never".
  - **`replace_stale_tunnel` files it as a drop** (`tunnel_failures`, the
    `(dropped N×, last: …)` note), keeps the dead session's stderr, and
    rotates the bastion through `note_tunnel_failover` like a young death:
    the hang is usually the token, but the rotation keeps every bastion so
    trying the other costs nothing. Dropping the `Tunnel` kills the child.
  - `the_poll_replaces_a_stale_session_and_resets_the_count_once_bound`
    scans the poll for all three halves — the verdict, the replacement, and
    the reset — because restoring the old `continue` would look like a
    tidy-up.
  - **The `(dropped N×, last: …)` note has no Clear and outlives the
    recovery on purpose.** It is session-lifetime history, not an error;
    it is what says a tunnel dropped and was repaired inside one poll.
- **Tunnels run `ssh -v`.** These processes are invisible and the session
  pane is their only account of themselves, so the handshake belongs in it:
  the failure above is diagnosed exactly by the `ssh -v` a user would run by
  hand, so it is run that way in the first place. `MAX_STDERR_LINES` is 500
  to hold the handshake *and* the channel errors that follow it.
- **The curl probe takes its endpoint from the environment's own forwards**,
  not from `accounts::vault_addr_for`. accounts.json ships as template data,
  so its host matched nothing real and the probe silently skipped every
  time. A declared address still wins where one is configured for real;
  otherwise the environment's own `vault` forward is used. Only an HTTP
  service is worth curling — probing Postgres or Kafka would report a
  working forward as broken — and having nothing to ask is a skip, since
  `is_bound` already covers whether ssh is listening.
- **The Status column shows uptime, not "running".** `is_running` is
  `try_wait` — it only says the ssh *process* exists, and `Tunnel::spawn`
  returns the moment it does, while an auth failure or a refused bind takes
  another second or two to arrive. A bare "running · N forward(s)" therefore
  read identically for a healthy session and one about to die, and with the
  15s restart poll a permanently broken environment claimed to be running for
  part of every cycle. Under `TUNNEL_PROVEN_AFTER` (10s) the row says
  `connecting… 3s`; past it, `up 4m · 3 forward(s)`. Surviving that long means
  ssh authenticated and bound every forward, since `ExitOnForwardFailure=yes`
  would have killed it otherwise. Uptime is also what distinguishes a working
  tunnel from one being restarted every poll — the latter never gets past
  seconds. The window requests a repaint while anything is connecting, or the
  counter would look stuck exactly when it is being watched.
- **Port Forwards reads strictly per environment — no account fallback.**
  `env_pem`, `env_ssh_user` and `env_bastion_selection` look up the exact
  `<account>.<ENV>` key only. The inheriting `resolve_pem` /
  `resolve_ssh_user` / `bastion_selection` still exist and are still right
  for Open in VS Code and the Scripts dialogs, where an account with one
  environment sets a value once in Settings and everything inherits it. They
  are wrong here: several accounts host **two** environments, so inheriting
  means whichever environment was configured first silently becomes the
  default for the other — the tunnel connects with the wrong key, and the
  Setup dialog prefilled that way is one Save from writing those values as
  this environment's own. `env_ssh_user` still defaults to `ec2-user`, since
  that is the AMI's own account rather than a sibling environment's answer.
- **`bastion_key` upper-cases the environment**, as `vscode_key` always has.
  `MMODAL_ENV` is free text, so an account tagged `dev1` on some instances
  and `DEV1` on others previously got one pem entry but *two* bastion
  entries. `bastion_key_legacy` still reads the old tag-cased spelling, so
  an existing selection survives the change without being re-picked.
- **A saved bastion missing from the inventory is kept and flagged**
  (`port_forward_login_bastion`), not cleared the way
  `retain_available_bastion` clears it for the Scripts dialogs. The
  terminated instance is the diagnosis; blanking the field turns "this broke"
  into "you never configured this".

**The secondary bastion is a failover, not just a Scripts setting.**
`start_port_tunnel` walks the pair via `tunnel_attempt_order`.

- **A bastion that will not resolve is skipped immediately** and the next is
  tried in the same call.
- **A session that dies young fails the bastion over.** The test is
  `Tunnel::age` at the moment the death is noticed, not the reason given: a
  session that never connected dies in seconds, while an old one is a good
  tunnel dropping, and moving that to the backup would be an overreaction.
  The 30s threshold has to clear the 15s poll — a session that died at 2s may
  not be noticed for another 15.
- **Sticky, and the rotation keeps every bastion.** A tunnel happily up on
  the secondary is not disturbed to go back; a failure *on* the secondary
  falls back to the primary, or one outage on the backup would leave nothing
  to try.
- **The preference is in memory only.** Which box a tunnel happens to be on
  is a fact about this run. Persisting it would mean an outage during one
  session quietly re-aimed every later one.
- **The Bastion column shows the box actually carrying the session**, flagged
  `(secondary)`. An environment quietly running on its backup otherwise looks
  exactly like a healthy one.

**Test login is the real tunnel, not a probe.** It spawns through
`Tunnel::spawn` with the actual `-L` forwards under
`ExitOnForwardFailure=yes` — port binding is where these sessions actually
die, so a connection-only test would pass on a setup that cannot forward.
`resolve_tunnel_launch` is shared with `start_port_tunnel`, so there is one
definition of "can this connect", and the test walks the same failover order.

- **The environment's tunnel is stopped first and the passing session is
  adopted.** A byte-identical session binds the same ports, so leaving the
  old one up fails the test with `Address already in use` *because* the thing
  works; and respawning after a pass would throw away the session just proven.
- **`login_test_in_flight` makes `poll_port_tunnels` and `sync_port_tunnels`
  skip that environment** for the duration. Without it the poll starts a
  competing session on the same ports and `ExitOnForwardFailure` kills both.
- **The watch is frame-polled, never blocking.** `is_running` is `try_wait`,
  the same idiom as `poll_port_tunnels`; egui is immediate mode and a 5s wait
  would freeze the app. `TestState::Running` owns the `Tunnel`, so closing the
  dialog mid-test kills the child via `Drop`.
- **Failure hints annotate stderr, never replace it**
  (`classify_tunnel_failure` returns `None` for anything unfamiliar). A
  confident wrong hint sends the user to change the wrong field.
- **Elapsed time is in both result log lines** because "should this be quick?"
  is otherwise unanswerable from the log, and the dialog counts up live so a
  slow connect looks slow rather than hung.

### File browser Upload — who the file ends up owned by

The upload writes through `sudo -n tee`, because the destination is usually a
directory the person's own account cannot write. That leaves the file owned by
**root**, which is useless to the user who just uploaded it. So the write now
chains a `chown` onto itself:

```
echo '<b64>' | base64 -d | sudo -n tee '<path>' > /dev/null \
  && { e=$(sudo -n chown '<user>': '<path>' 2>&1) && s=OK || s=FAIL; echo "__CHOWN_${s}__$e"; }
```

- **"The logged in user" cannot be answered by asking the box.** The file
  browser runs on its own hidden control channel
  (`ensure_control_channel`) — a *separate* SSM session that knows nothing
  about a `sudo su` typed in the visible terminal, so `whoami` there always
  says `ssm-user`. It is tracked instead from what was typed:
  `switch_user_target` pushes onto `PtySession.session_user_stack`, and
  `exit` / `logout` / Ctrl-D-on-an-empty-line pop it. `is_sudo_su_line` was
  folded into that function — the re-prep trigger and the chown target read
  the same line, so they cannot disagree about what a switch means.
- **It is a stack, so nesting unwinds correctly.** `sudo su - john` →
  `sudo su -` → `exit` lands back on john, not on the SSM login. An `exit`
  against an empty stack is a no-op — that one is leaving the SSM session
  itself. `the_tracked_login_follows_a_real_session_line_by_line` walks a
  whole session asserting the answer after every line.
- **`su` counts with or without `sudo`.** Once you are root, `su - <user>`
  is what people actually type; tracking only the `sudo` spelling left the
  tab believing it was still root and handed the file back to root.
  `sudo -i` / `sudo -s` count too. `su -c '…'` does not — it runs a command
  rather than opening a shell to sit in.
- **Pastes are scanned as well as keystrokes.** `paste_to_connection_tab`
  writes straight to the PTY writer and never goes through
  `send_raw_bytes_to_connection_tab`, so a `sudo su - <user>` inside a
  Scripts-menu body would move the shell with the tab none the wiser.
  `apply_pasted_lines_to_user_stack` applies the same scan and returns the
  trailing unterminated fragment to seed `input_line_buf`, so a paste with
  no final newline is completed by the Enter typed after it.
- **A `su` that *fails* is still counted**, because nothing local can know
  it failed — a typo'd or nonexistent account leaves the tab tracking a
  login it never reached. That does not fail silently: the chown to that
  name is refused and the yellow note says so, naming it.
- **An empty stack is not a failure to answer.** It means the tab is still on
  the login the SSM session opened as — which the control channel *shares* —
  so the command resolves it remotely with `id -un`. Hardcoding `ssm-user`
  would only be right by coincidence.
- **The name is whitelisted, not escaped** (`is_safe_remote_username`). It is
  scraped from a line a user typed into a terminal and interpolated into a
  shell command, the same stance `vault_iam` takes with ARNs. A refused name
  falls back to `id -un`, so the handover still happens.
- **The group is a bare trailing `:`**, so chown uses the account's own login
  group. Every account `create_new_user.sh` makes has a private group of its
  own name (see the uid/gid section), but a `<user>:<user>` spelling would
  fail outright on an account that does not.
- **The verdict marker is assembled at runtime** (`__CHOWN_${s}__`), for the
  reason `vault_iam`'s sentinel is: the shell echoes the command line before
  running it, so a literal `__CHOWN_OK__` in the command would match the echo
  and report success no matter what chown did. `parse_chown_marker` checks
  FAIL first.
- **The braces are load-bearing.** Flat, the trailing `|| s=FAIL` also catches
  a *write* that failed and reports it as a refused chown — a verdict about a
  file that was never there. Grouped, a failed write emits no marker, which
  reads as ownership *unconfirmed*: the truthful answer, since
  `exec_remote_command` discards the exit code and nothing here actually knows
  the write's fate.
- **A failed chown is a warning, never a failed upload.** The bytes are on the
  box; calling it a failure sends someone looking for a file that is already
  there. It surfaces as a yellow line under the Upload button
  (`FileBrowserState.upload_note`) and a `log_warn`. The expected case is the
  EFS home mount, where root is squashed to `nobody` and cannot chown at all —
  the message carries chown's own reason, which is the whole diagnosis.
- **The Upload button names the account before a file is picked**
  (`on_hover_text`, plus a weak `as <user>` beside it). The tracked login is
  scraped, so the user is the only one who can catch it being wrong — and
  afterwards the file already belongs to someone.
- **`--parameters` is JSON, never the CLI's shorthand** (`ssm_parameters_arg`).
  Shorthand `commands=["…"]` ends a value at the first unescaped double
  quote, so *this* command — which has them in both forms, the
  `echo "__CHOWN_${s}__$e"` marker and the `"$(id -un)":` owner fallback —
  was rejected by argument validation before a byte was sent:
  `Error parsing parameter '--parameters': Expected: ',', received: '_'`.
  It stayed hidden from feb303e (2026-08-20) until a real upload hit it
  on 2026-08-21, because the file browser
  normally runs on the control channel; `ssm_send_command` is only the
  fallback for when that session is unusable, so uploads worked until the
  day one fell back. Any new command sent this way inherits the fix, and
  `send_command_parameters_survive_a_command_with_double_quotes` pins it.
- The editor's **Save** path is untouched: `tee` truncates rather than
  recreates, so saving an existing file preserves its owner.

### The Details tab: volumes, IAM role, security groups

"See Details" spawns one worker thread that makes three `aws` calls and posts
results back as they arrive, so the panel fills top-down rather than after the
slowest one.

- **Volumes and security groups are separate `ProcEvent`s** (`VolumeResult`,
  `SecurityGroupResult`). They are different APIs needing different IAM
  permissions — `ec2:DescribeSecurityGroups` is commonly granted where
  `ec2:DescribeVolumes` is not — so one failing must not blank the other.
- **The IAM role and the group ids come from one `describe-instances`**
  (`fetch_instance_extras`). They were two calls on the same instance for a
  while; they answer the same query, so they are one.
- **`Instance` carries no security groups**, and adding them would mean an
  extra call per instance across the whole inventory. That is why the Details
  tab fetches them and why `filter::searchable_text` cannot match on them.
- **A rule is rendered per *source*, not per permission.** The API models a
  permission as one protocol/port range with a list of sources; the console
  lists a line each, and so does `sg_rules`. Showing only the first CIDR would
  hide who else can reach the box, which is the question the panel answers.
  Sources are `IpRanges`, `Ipv6Ranges`, `UserIdGroupPairs` (rendered
  `sg-… (name)`, or the bare id for a peer in another account, which comes
  back nameless) and `PrefixListIds`.
  A permission carrying **no** sources yields no rows — a row with an empty
  source column reads as "open to anything".
- **`"-1"` is the API's spelling of "every protocol"** and such a rule has no
  ports at all; both surface as `All`. A `-1` port means the same thing.
- **Parsing is a pure function over the JSON** (`parse_security_groups`), so
  the call uses no `--query` and the flattening is unit-tested without AWS.
  `fetch_volumes` predates that split and still parses inline, untested.
- **An unexpected response yields no groups, never an error.** This is one
  section of a panel; "None found" is recoverable where a panic is not.
- **Groups are sorted by name**: the API's order is not stable between calls,
  and sections that reshuffle between visits are hard to read.
- **An instance with no groups makes no second call** — `--group-ids` with
  nothing after it is an error, not an empty result.

### Inventory: Start / Stop / Restart an instance

The row right-click menu carries **Start instance**, **Stop instance** and
**Restart (stop -> start)**. The decisions live in `src/power.rs` — state
strings and durations in, verdicts and sentences out — so the parts that can
be *wrong* are settled by tests rather than by reading a worker loop; the AWS
calls and the thread that sequences them are in the GUI binary.

- **Restart is a stop and a start, and never `ec2 reboot-instances`.** A
  reboot keeps the same underlying host and never reports `stopped`, which is
  not what was asked for. `nothing_here_ever_calls_reboot_instances` scans the
  GUI file so it cannot creep back in as a simplification.
- **The 20s hold is *additional* to a poll, not a substitute for it.** A real
  stop takes 30-90s to reach `stopped`, so a bare 20-second sleep would call
  `start-instances` while the instance was still `stopping`, be refused with
  `IncorrectInstanceState`, and leave the box down with the restart half
  done. The worker polls `describe-instances` every 5s until the state is
  actually `stopped`, *then* holds `SETTLE_SECS` (20) so the shutdown is
  visible, then starts.
- **`stopping` must never satisfy `is_stopped`.** Reading it as done is
  precisely the early start the poll exists to prevent, and it is one
  character away in the source.
- **`poll_is_hopeless` ends the wait early for `terminated` /
  `shutting-down`.** Those never reach `stopped`, so the poll would otherwise
  sit through the full five-minute timeout before saying anything.
- **A single failed `describe-instances` costs one poll, not the run.** The
  poll has minutes of budget and a transient API error must not abandon a box
  on its way down; a read that keeps failing runs the clock out and is
  reported with the state named `unreadable`.
- **Every failure after the stop has landed says the instance is stopped and
  was NOT started.** That is the state a human is left to finish by hand, and
  a message that only says "restart failed" does not tell them which half ran.
- **The state is re-read inside the worker, and `action_allowed` runs again
  there.** The row can be 45s stale (the inventory cache) and the dialog may
  have sat open longer; the menu's answer is a courtesy, the worker's is the
  one that counts. It is also checked a third time when the dialog renders, so
  a refresh underneath an open dialog disables the button.
- **`action_allowed` refuses an unrecognised state** rather than acting on it.
  The column is fed by `describe-instances`, so anything outside the six
  documented values means we are not reading what we think we are — and a
  `stop-instances` on that guess is the expensive direction to be wrong.
- **Restart on an already-stopped instance is refused, not downgraded to a
  Start.** Turning a click on one action into a different one is exactly the
  silent substitution this menu must not make; the refusal points at Start.
- **Live mode only.** Sim fakes `auth_status: Ok`, so the refusal is on
  `context.mode`, not on credentials. Sim's whole promise is that it makes no
  real AWS calls.
- **The account comes from whichever cached inventory holds the id**
  (`context_for_instance`), not from the selected profile: the table shows
  rows from several accounts at once, and acting with the wrong account's
  credentials finds nothing — which reads exactly like a permissions failure.
  The See Details path deliberately still inlines that lookup: its menu
  closure already borrows `self` mutably, and a `&self` call there collides
  with the row loop's borrow of `self.filtered`, while borrowing the two
  fields directly is captured per-field.
- **All three confirm.** The entries sit in a row menu beside Quick Connect
  and a misclick that stops a production box has no undo. The dialog names the
  instance, the account, the region and the current state, and for Restart it
  lists the four steps and says outright that it is *not* an EC2 reboot.
- **`power_in_flight` is claimed before the spawn**, for the reason
  `ReaperInFlight` is: two clicks landing in one frame would otherwise both
  pass the check and put two stop-and-starts on one box. The worker clears its
  own id as well as the event handler, so a send that fails while the app is
  closing cannot leave an instance permanently claimed.
- **The status line auto-hides on success and waits to be dismissed on
  failure**, and expiry is judged **at render** with `request_repaint_after`
  for the instant it falls due — egui only redraws when something happens, so
  a timer merely *checked* on a frame fires whenever the next frame happens to
  occur. Same mistake the tunnel banner already made and fixed. The running
  line repaints twice a second, or the `stopping… 25s` counter looks stuck
  exactly while it is being watched.
- **A finished run forces an inventory refresh** through `enqueue_refresh`
  (not `spawn_refresh`, so the one-at-a-time limit holds). The State column is
  wrong whichever way the run went — a failed restart still stopped the box —
  and the 45s cache would otherwise answer with the old value.
- **Gated by `instance_power` in `assets/features.json`, which needs
  `enabled: true` *and* the username on `allowed_users`** — the two-key stance
  `reaper` and `fed_auth` take, so a stray `["*"]` cannot arm live start/stop
  for a whole site on its own. It ships closed, so **you will not see the
  entries until you add your OS username and rebuild**. `instance_power=` is
  on the startup `gates:` line. The entries are hidden rather than greyed out:
  a disabled "Stop instance" invites a question whose answer the gates line
  already records. `the_power_menu_entries_stay_behind_the_allow_list` pins
  that the menu stays inside that `if` and that one place raises a request.

### Inventory sub-tabs: the other AWS resource types

The Inventory page carries a second tab row — `EC2 · Target Groups · Load
Balancers · ASG · S3 · Route 53` (`InventoryTab::all()`; Target Groups is
second because it was the resource type phase 1 actually built, and the rest
follow build order, not alphabetical or importance) — listing each resource
type across the same multi-account pool the EC2 table draws from. `MainTab`
is untouched: these live *inside* the Inventory panel, so the top-level bar
stays at four entries rather than growing to nine.

**Almost every call here is a describe.** The one exception is the ASG
capacity edit — see "Editing ASG capacity" below, including why it has no
`allowed_users` gate when every other write in this app does.

**All five resource types are built.** Phase 1 built the scaffolding and
Target Groups; phase 2 added Load Balancers and changed no scaffolding at
all, which is what the phasing was for. Phase 3 (ASG) moved exactly one
thing — see "The shared fetch plumbing" below. Phase 4 (S3) was the first
**global** service and the first user of `classify_absent`, both of which
phase 1 had built the scaffolding for; phase 5 (Route 53) is the second
global one and inherited that unchanged. The spec is
`docs/superpowers/specs/2026-09-08-aws-resource-browser-design.md`.

`render_resource_panel` no longer has a "not built yet" fallback, and
`every_inventory_sub_tab_is_built` pins that it stays gone: with every
`ResourceKind` carrying its own arm the match is exhaustive, so a sixth
resource type is a compile error rather than a tab that renders nothing.

#### The shared fetch plumbing lives in `resources`, not in a resource module

`FetchError` and `run_cli` started life in `elb.rs` and moved to
`src/resources.rs` when `asg.rs` needed them. `elb` re-exports `FetchError`,
so `elb::FetchError` still means what it always did, and **it must never
become a distinct type again**: "what a denial is" is a fact about the AWS
CLI, not about load balancing. A per-module copy would let one sub-tab treat
an `AccessDenied` as an ordinary failure while its neighbour switched a column
off, with nothing on screen saying why the two behaved differently.

That is the one bit of the deferred C1 finding that was worth doing eagerly.
The **cache and the multi-account pooling still live in the GUI file**, not in
`resources` as the spec asks; phases 4 and 5 inherit that.

#### Load Balancers (ALB and NLB)

Columns are `Name · Type · Scheme · State · DNS Name` — five, not the spec's
seven, for the reason the Target Groups table is four: VPC and Account are
true but rarely looked at, and both stay searchable and in the detail view.

- **Type renders `ALB` / `NLB` / `GWLB`**, which is what anyone says out
  loud, while `load_balancer_searchable_text` carries the API's own word too
  — so typing `application` still finds it. A label that is not searchable
  under the name the API uses is a search that looks broken.
- **`active` is the one state with NO colour.** A table where every row is
  coloured has said nothing; colouring this column is for the rare states.
  `active_impaired` is amber *despite containing the word active* — it is
  not a working load balancer, which is exactly what a
  `starts_with("active")` would have called it, and there is a test saying
  so.
- **`State.Code` is nested**, not a top-level string. Reading it flat gives
  every load balancer the same "unknown".
- **A network load balancer has no security groups**, so the detail view
  says `none` rather than a dash: a dash there reads as "could not tell".
- **Listener rules arrive in two different shapes.** A rule made in the
  console carries per-field config (`PathPatternConfig.Values`); one made by
  Terraform often carries the old flat `Values`. Forward actions are the
  same — a single `TargetGroupArn`, or the weighted
  `ForwardConfig.TargetGroups` list. `describe_conditions` and
  `forward_target_names` read both, because reading one makes half the rules
  look like they do nothing.
- **Rules sort by NUMERIC priority with the catch-all last.** Sorted as
  strings, `10` comes before `2`; and `default` sorts last because that is
  when it fires.
- **A forward names its target group, not its ARN.** The ARN is a hundred
  characters of which about ten carry the answer, and the panel is read
  rather than parsed.
- **Rules are their own `Result` per listener.** Reading them is a call per
  listener, and a token that can list listeners but not their rules must
  leave the listeners readable — the same rule the EC2 Details tab follows
  for volumes and security groups.


#### ASG (auto scaling groups)

Columns are `Name · Desired · Min · Max · Instances · Health check` — six, and
five of them narrow. What an operator reads off this table is *is it holding
what it is meant to hold*, which is Desired against Instances, with Min and
Max saying whether it has room to move. The launch template, the zones, the
subnets, the target groups and the account are all still searchable and all
still in the detail view — the same trade the other two tables made.

- **`describe-auto-scaling-groups` answers almost everything in ONE call.**
  The instances with their lifecycle and health, the tags, the target group
  ARNs and the suspended processes all arrive with the list. So unlike target
  group health there is **no lazy per-row fetch and no priority list** — the
  Instances column fills for free, and the detail panel's whole top half
  renders with nothing in flight. Only three things need their own calls:
  scaling policies, scheduled actions and recent activity.
- **A mixed instances policy carries NO top-level `LaunchTemplate`.** An ASG
  has three ways of naming where its instances come from — `LaunchTemplate`,
  `MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification`, and the
  legacy `LaunchConfigurationName` — and reading only the first leaves the
  field blank on exactly the groups most worth looking at. `LaunchSource` is
  an enum over all three, and a mixed policy is **labelled as one**: the
  instance types actually launched come from the policy's overrides, not from
  the template, so calling it a plain template would misdescribe the group.
- **`VPCZoneIdentifier` is ONE comma-separated string, not a list.** Read as a
  list it yields nothing; rendered raw it puts `subnet-a,subnet-b,subnet-c` in
  a cell. The API has been seen emitting a trailing comma.
- **`MaxInstanceLifetime: 0` means "no limit", not zero seconds.** Rendered
  raw it says `0s` beside fields whose other values are days, which reads as
  instances being replaced instantly.
- **`Status` is set only while a group is being deleted.** The detail grid
  shows that row only when it is present — a permanently blank Status row
  reads as a field we failed to fill.
- **Serving requires BOTH `InService` and `Healthy`.** An instance can be
  `InService` and `Unhealthy` — that is precisely a box about to be replaced —
  and `Healthy` while still `Pending`, which is one not carrying traffic yet.
  Counting either as serving overstates the group in the direction that hides
  an outage.
- **A group scaled deliberately to zero is not a failure.** `asg_instances_colour`
  returns `None` when desired is 0, or every overnight-scaled group would be
  painted red. Red is only for a group that is supposed to be serving and has
  nothing serving; amber is short of desired. A group holding what it was
  asked to hold gets no colour at all — the same rule `lb_state_colour` follows
  for `active`.
- **An empty group reads `no instances`, in words** — not `0/0`, not a dash.
  Same lesson as the Target Groups table's `no targets`: a dash in a column
  whose other values are numbers reads as "we never got an answer".
- **The Instances cell hides *why*, and the hover is where that lives.** An
  instance can be missing from the numerator because it is unhealthy, because
  it is pending, or because it is on standby, and those are three different
  situations. `asg_instances_hover` breaks the fraction down by
  lifecycle/health rather than the table growing a seventh column.
- **A scheduled action's cron is always shown with its timezone**, defaulting
  to UTC where the action declares none. A cron read in the wrong zone is off
  by hours, which is exactly the mistake somebody makes reading `0 22 * * *`
  as local. And `scheduled_action_sets` lists only the sizes the action
  actually sets: an action may set any subset of the three, and rendering an
  unset one as `0` would describe an action that scales the group to nothing.
- **The activity section exists for the `Cause` field.** "An instance was
  terminated" is not an answer; "because a target tracking policy changed the
  desired capacity from 3 to 2" is. It hangs off the description as hover so
  the column stays readable, and the read is bounded at the call
  (`ACTIVITY_LIMIT`, `--max-items`) — the history goes back six weeks and a
  group that flaps has thousands of entries.
- **The three detail calls take the group's NAME**, not its ARN, which is what
  the API accepts; the ARN is what the tab is keyed on.
- **`detail_section` is the shared not-yet / failed / empty preamble.** Four
  states that must never look alike — still loading, refused, genuinely empty,
  and here it is — and three sections each writing that match by hand is three
  chances to get one wrong.
- **An ASG is the one resource here that carries `MMODAL_ENV`**, since its tags
  come with the list, so `detail_subject_color` answers it exactly rather than
  guessing from the name the way a target group and a load balancer have to.
  The name stays the fallback for a group nobody tagged.
- **`resource_empty_note` has its own ASG arm**: "No ASG in the selected
  account(s)" reads as a typo. `ResourceKind::label` is a tab title, not a noun
  that fits into a sentence.

#### Editing ASG capacity (the one write in the resource browser)

**Edit Capacity** — on the ASG row's right-click menu and beside Copy All in
its detail panel — sets a group's min, desired and max in one
`update-auto-scaling-group`. Everything else under Inventory sub-tabs is a
describe; this launches and terminates real instances.

**It has NO features.json gate, at the maintainer's explicit request**, unlike
`instance_power` (which needs `enabled: true` *and* `allowed_users`) and every
other write in this app. That decision was made knowingly and the consequence
is the whole reason the rest of this section is written the way it is: **the
confirmation dialog is the entire guard**, so it is not decoration and must
not be simplified into a bare Apply button. If a gate is ever wanted, it is
`asg_capacity` in features.json plus a `Features::` accessor, and it belongs
in front of both entry points (`request_asg_capacity` is the one chokepoint).

- **Apply needs a clean set of numbers AND a separate tick**, and the tick
  **names the group** — the moment somebody notices they are aimed at the
  wrong one has to be before the click, not after.
  `the_capacity_apply_button_needs_the_tick_as_well_as_valid_numbers` pins all
  three, because with no allow-list in front of the feature that checkbox is
  the only thing standing in front of a live scale-in.
- **`asg::set_capacity` has exactly ONE call site**, inside
  `start_asg_capacity_run`, which re-parses and re-checks before it spawns.
  `a_capacity_change_is_only_ever_sent_from_the_confirmed_path` pins the count
  *and* the ordering, in the shape of
  `nothing_here_ever_calls_reboot_instances` — a second call site added later
  (a "scale to zero" menu entry, say) would bypass the confirmation and
  nothing else in the suite would notice. Both scans read only the half of
  the file above `mod tests {`, since each test quotes the very strings it is
  counting.
- **All three values are always sent, even the unchanged ones.** Sending a
  subset hands the outcome to AWS's own coupling rules: raising `MinSize`
  without naming a desired capacity silently raises desired to match, and
  lowering `MaxSize` silently lowers it. What landed would then not be what
  the dialog showed. With all three named an inconsistent set is a hard
  `ValidationError` instead of a silent change — and `check_capacity` has
  already refused it locally anyway.
- **Every refusal is decided locally, before Apply enables.** A
  `ValidationError` arrives seconds later out of a subprocess, after the user
  already agreed to something, and it names the API's field rather than the
  box they typed in. `CapacityProblem` names the box.
- **`min > max` is reported ahead of desired's place inside it.** Both are
  true of `min 9, desired 9, max 1`, and "min cannot be above max" is the
  fault somebody actually made; the ordering in `check_capacity` is what
  decides that.
- **A blank box is refused, never defaulted.** An empty Desired silently
  meaning zero is one keystroke away from scaling a group to nothing.
- **An edit that changes nothing is refused** (`NoChange`). It is still a
  write against a live group.
- **The dialog says how many instances start or stop**, and terminating is
  coloured as the destructive direction. "desired 5 -> 2" without "this
  TERMINATES 3 instances" understates what is about to happen.
  - **`capacity_effect` counts the instances the group ACTUALLY HOLDS**, not
    its current desired capacity. Those two disagree exactly when a group is
    mid-scale, and the real count is what AWS reconciles to.
  - **It returns `None` when desired is unchanged.** A group already short of
    desired is already launching instances; reporting that as the consequence
    of a min/max-only edit would blame this change for something it did not
    cause.
- **Live mode only**, refused on `options.mode` rather than on credentials —
  sim fakes `auth_status: Ok`. The ASG sub-tab renders the sim note instead of
  a table so there is no row to reach this from today, but that is a fact
  about the render, not a guarantee, and `request_asg_capacity` is the
  guarantee.
- **An unauthorized account is refused up front** rather than spending an
  `aws` invocation to be told no.
- **`asg_capacity_in_flight` is claimed before the spawn**, for the reason
  `ReaperInFlight` and `power_in_flight` are: two clicks landing in one frame
  would otherwise both pass the check. The worker clears its own ARN as well
  as the event handler, so a send that fails while the app is closing cannot
  leave a group permanently claimed.
- **A landed edit backdates that account's cached list** rather than removing
  it, and clears its recorded failure. The table is showing the numbers the
  edit was called with, which are wrong the moment it lands; removing the
  entry would blank the table until the reply arrives, and a list that flashes
  empty reads as "there is nothing here". The failure record is a cooldown and
  would otherwise hold off the very refetch this just earned.
- **The status line is drawn wherever the Start/Stop/Restart one is** — the
  shared Inventory row (so it survives clicking to another sub-tab) and the
  top of the ASG detail panel (so an edit started from there reports itself
  without going back). Success auto-hides after `ASG_CAPACITY_OK_BANNER`, a
  failure waits to be dismissed, and expiry is judged **at render** with
  `request_repaint_after` for the instant it falls due. That mistake — a timer
  merely *checked* on a frame, firing whenever the next frame happens to
  occur — has now been made and fixed five times in this file.
- Both entry points defer: the row menu writes into `pending_capacity` and
  applies it after the table is drawn, and the detail panel's button sets a
  flag read after its `ui.horizontal` closes. The row loop borrows `rows` and
  the header closure borrows `ui`, so a `&mut self` call in either place does
  not compile.


#### S3 buckets

Columns are `Name · Region · Created` — three, because three is **everything
`list-buckets` returns**. Size, object count, whether it is public: none of
those are in the list reply and each is a call per bucket. The table is a
finder; the detail view is where the configuration lives. **Object contents
are out of scope** — this browses configuration and never lists or reads
objects.

- **S3 is global, and that is not a detail.** `list-buckets` returns the same
  answer whichever region the CLI is pointed at, so `resources::cache_key`
  omits the region (`ResourceKind::is_global`) — otherwise every bucket is
  listed once per region the user has visited. The knock-on is the trap:
  **one account checked in two regions produces the SAME cache key twice**,
  where a regional kind would produce two distinct ones. So
  `current_bucket_keys` **dedupes**, and without it every bucket is counted
  twice in the total and rendered twice in the table.
  `one_account_in_two_regions_is_one_bucket_list_but_two_target_group_lists`
  pins the property that makes the dedupe necessary and
  `the_bucket_key_list_dedupes` pins that it is actually written. `ensure_buckets`
  is safe for a different reason — the first pass inserts the key into
  `bucket_list_loading` and the second finds it there — and that is noted in
  its doc comment so it does not get "simplified" away.
- **`BucketRegion` is read from the list where the CLI provides it and left
  blank where it does not.** It arrived in `ListBuckets` relatively recently;
  an older CLI omits it. The alternative — one `get-bucket-location` per
  bucket — turns opening the tab into a call per row on an account with
  hundreds of buckets, which is the trap the Target Groups health column
  already records. The cell then reads **`not reported`**, in words: a dash in
  a column whose other values are region names reads as "this bucket has no
  region", which is not a thing a bucket can be.
- **A bucket is addressed in its OWN region.** Several `s3api` calls answer a
  bucket in another region with `PermanentRedirect` rather than following it,
  so pointing every detail call at the account's configured region fails on
  exactly the buckets that are not in it — and a redirect reads like a
  permissions problem. `Bucket::call_region` falls back to the account's
  region when the CLI reported none, which is what the call would have used
  anyway.
- **The bucket NAME is the Details tab key**, not an ARN. The list reply
  carries no ARN, and a bucket name is globally unique across all of AWS, so
  two accounts cannot collide.

##### The eight detail sections, and why `classify_absent` exists

Each section is one `s3api` call on its own `ProcEvent::BucketDetail`
message. They are eight separate IAM permissions, and a role that can read
the tags but not the policy must still see the tags — the EC2 Details tab's
volumes/security-groups rule taken to its conclusion. `BucketDetailState`
holds them in a `HashMap<BucketSection, SectionResult>` rather than eight
`Option` fields: eight fields on the struct plus eight on the event is where
a section quietly gets wired to the wrong slot, and an absent key is exactly
the "not answered yet" a spinner renders.

- **`SectionResult` has four variants and they must never render alike.**
  This is what `resources::classify_absent` was built in phase 1 for. The S3
  API reports "this bucket has no lifecycle policy" by exiting **non-zero**
  (`NoSuchBucketPolicy`, `NoSuchLifecycleConfiguration`, `NoSuchTagSet`,
  `ServerSideEncryptionConfigurationNotFoundError`,
  `NoSuchPublicAccessBlockConfiguration`), so reading every failure as an
  error makes an ordinary bucket look broken — and reading every failure as
  "None" hides a permissions hole. **`fetch_section` re-classifies**:
  `FetchError::from_stderr` deliberately keeps the absent codes as failures,
  because a *list* call has no "nothing configured" answer, and this is the
  one caller for which they do.
- **Public access is rendered FIRST**, and its absence is the one absence in
  this panel that is not benign. No public access block means nothing at the
  bucket level stops it being made public, so `BucketSection::absent_note`
  returns a worrying flag for that section and only that one — the rest are
  an ordinary bucket and must not be dressed up as a problem.
  `an_absent_public_access_block_is_the_one_worrying_absence` pins both
  halves.
- **Anything short of all four flags is worrying, and the note names the ones
  that are OFF.** They are not independent safeguards partly covering for
  each other — public policies blocked with public ACLs allowed is a
  reachable bucket — and "3 of 4" reads as mostly fine.
- **A missing flag is read as `false`, never as absent.** The API omits a flag
  it has never been given a value for; defaulting that to "blocked" reports a
  bucket as protected by a setting nobody ever set.
- **`BucketFacts::Verdict` exists for exactly one section.** Four booleans is
  not an answer to "can this bucket be made public", and that question is the
  one thing on this panel somebody is actually checking. Every other section
  genuinely is just rows.
- **The bucket policy arrives as a JSON string INSIDE a JSON object**, so the
  raw reply is one escaped line. It is re-parsed and pretty-printed; a policy
  that will not re-parse is shown verbatim rather than dropped, since it is
  the document somebody opened the panel to read.
- **`get-bucket-logging` reports "off" with a SUCCESS and an empty object**,
  unlike its neighbours which report it by failing. The parser turns that into
  the same `Absent` everything else produces.
- **Versioning's empty reply is `Never enabled`, not absent.** It is the one
  section where "nothing configured" is a real reportable state of the bucket,
  and a bucket that never had versioning is a different thing from one where
  it was enabled and then `Suspended`.
- **A lifecycle rule always states its scope, including "whole bucket".** A
  rule expiring everything after 30 days and one expiring `logs/` after 30
  days are very different rules, and omitting the scope when there is none
  renders the dangerous one as the safe one. The filter is `Filter` on a v2
  rule and a bare `Prefix` on a v1 one and a real account has both, so reading
  only one shows half the rules as bucket-wide when they are not. An unnamed
  rule renders as `(unnamed)` — legal, common, and an empty key column reads
  as a rendering fault.
- **Copy All renders every section, including the empty ones.** An absent
  heading in a pasted block reads as "this bucket has none of that", which for
  the public access block is the exact opposite of what an absence means.
  `a_refused_section_never_reads_as_an_absent_one` pins that refused and
  absent stay distinguishable in the copied text too, not only on screen.


#### Route 53 hosted zones

Columns are `Name · Type · Records · Zone ID` — four. The comment and the
managing service are searchable and in the detail view but earn no column;
the record count does, because it is the difference between a zone somebody
uses and a zone somebody forgot to delete.

**Route 53 is global, like S3**, so everything under "S3 buckets" about the
region-less cache key applies here too — `current_hosted_zone_keys` dedupes
for exactly the same reason, and `ensure_hosted_zones` is safe for the same
different reason (the loading set).

- **The API's id is `/hostedzone/Z1234567890ABC`; the id everyone else uses
  is `Z1234567890ABC`.** `strip_zone_prefix` drops the prefix, because the
  bare form is what the console shows, what Terraform state holds, and what
  somebody pastes into a search box. The API accepts either as an argument,
  so this is purely about what a human reads.
- **Every name comes back fully qualified and octal-escaped.** `example.com.`
  is the zone `example.com`, and **`\052.example.com.` is `*.example.com`** —
  Route 53 escapes `*` and `@` along with everything non-printable. A
  wildcard record rendered raw reads as a parse failure, and it is exactly
  the record somebody opens a zone to find. `decode_dns_name` unescapes and
  `display_name` also drops the trailing dot; the escapes are decoded **once,
  at parse time**, so the detail view's filter matches what the row shows.
  - A backslash that is not a three-digit octal escape is kept verbatim.
    This is a name; dropping a character from it is worse than showing an
    odd one.
  - The root (`.`) keeps its dot — stripping it leaves an empty string,
    which renders as a missing name rather than as the root.
  - The search haystack carries the name **both ways**, so `example.com` and
    `example.com.` both find the row.
- **Two zones can share a name.** One public and one private for the same
  domain is an ordinary split-horizon setup, so the zone id is the sort
  tiebreak (or the pair swap places between visits) *and* the
  `DetailSubject::key` (or two tabs collapse into one showing whichever was
  opened last).
- **An alias record has NO TTL and NO `ResourceRecords`.** It carries an
  `AliasTarget` instead, and reading only `ResourceRecords` renders every
  alias as an empty row — which is most of the interesting records in a real
  zone, since an alias is how a load balancer gets pointed at. `record_value`
  renders `ALIAS -> <target>`, deliberately distinct from a CNAME to the same
  place: an alias is resolved by Route 53 at query time and is free, and a
  CNAME is neither. The TTL cell then says **`alias`** rather than a dash — a
  dash in a column of numbers reads as "we could not read it", and this
  explains why there is nothing there.
- **A record with neither an alias nor values says `no value`.** A blank cell
  reads as a record pointing at nothing.
- **The five routing policies live in five unrelated fields** — `Weight`,
  `Failover`, `Region`, `GeoLocation`, `MultiValueAnswer` — so there is no
  one field to render, and a record showing only its `SetIdentifier` says
  nothing about *why* there are three records with one name. The cell carries
  the policy **and** the identifier: the identifier alone does not say what
  the policy is, and the policy alone does not say which of the three this
  row is. The health check hangs off the hover, since it decides whether the
  record is answered at all and has nowhere else to go.
- **The records read is bounded at `RECORD_LIMIT` (500) and says when it was
  cut short.** A busy zone holds thousands and every one is a row in a grid
  inside one scroll area; a table silently showing the first 500 of 4000
  answers "is this name in the zone?" wrongly. The truncation note is amber
  and appears in the copied text too.
- **The records table has its own filter box**, like the target group detail
  view's target table: the global search bar filters the zone *list*, and a
  zone can hold hundreds of records. The filter is written back to
  `ZoneDetailState` after the scroll area closes, because the panel renders
  from a clone of that state.
- **Copy All takes every record, never the filtered view.** The filter box
  narrows what is on screen while somebody hunts for one name; Copy All is
  for taking the zone away with you, and silently copying a subset is the
  kind of thing found out much later.
- **The delegation section follows the zone kind.** A public zone has name
  servers and a private one has VPCs, so the *heading* changes rather than a
  section sitting there permanently empty — "Name servers: none" on a private
  zone reads as a zone whose delegation failed. The name servers get one copy
  button for the whole block, since they are handed to a registrar together.
- **Zone tags are nested under `ResourceTagSet`**, unlike ELB's flat
  `describe-tags`. Reading it flat yields no tags on every single zone, and
  `zone_tags_are_read_from_their_nested_home` asserts the flat shape does
  *not* accidentally work, or the nesting would be untested.


#### Click a header to sort — all five tables

Every resource table sorts by any of its columns, ascending or descending,
by clicking the header. **Exactly what the EC2 table does**, including that
a third click keeps toggling rather than clearing back to the default order:
inventing a variation on the table beside it is how two tables in one app
come to behave differently.

- **One `render_resource_header` serves all five.** It owns the sort arrow,
  the click, the pointing-hand cursor and the drag-to-resize handle. It
  replaced five near-identical 45-line blocks, which is exactly the drift
  risk it exists to remove — five copies is five chances for one table to
  sort the other way on a first click, or to lose its resize handle in a
  later edit. `every_resource_table_draws_its_header_through_the_shared_renderer`
  pins the call count.
- **Sorting is suppressed while the pointer is in the resize zone**, or
  letting go of a column drag would also re-sort the table under it.
- **A header cell is hittable across its whole column, not just its
  letters** — `cell_rect`. `allocate_ui_with_layout` returns the rect its
  CONTENT used, not the space it was given, so `Name` in a 400px column came
  back about 40px wide. Interacting over that is what made a header sort only
  when the click landed on the text, and it put the **resize handle in the
  middle of the column** for the same reason, since that is measured from the
  same rect. Every row cell goes through it too (`tg_cell`, and the
  hand-built name / DNS / zone-id cells): a short value in a wide column left
  the rest of the row dead, which the row `union` had been hiding by spanning
  the gaps between cells. `a_cell_rect_is_as_wide_as_its_column_not_as_its_text`
  and `the_header_click_and_its_resize_handle_measure_the_same_rect` pin both
  halves.
- **The arrow is ASCII** (` ^` / ` v`), taken from `SortDirection::arrow`,
  which the EC2 header already used. egui's default font carries nothing
  from Unicode's Arrows block, and this file has shipped an empty box three
  separate times for forgetting that;
  `the_sort_arrow_uses_glyphs_the_font_can_actually_draw` is the cheap guard.
- **`ResourceSort.column` is an index into that kind's `*_COLUMN_LABELS`**,
  which is already how `*_col_widths` is keyed — one addressing scheme for
  the two things a header cell owns, rather than a second enum per table. A
  column index past the end compares `Equal` rather than panicking, so a
  table that gains a column without gaining a comparator arm degrades.
- **`resource_sorts` is keyed per `ResourceKind`.** The five tables have
  nothing to do with each other, and sorting Load Balancers by State must
  not re-sort Target Groups by whatever their third column happens to be.
  Session state, like the column widths beside it.
- **The default order is applied FIRST and always**, then the chosen column
  on top of it with `sort_by`, which is stable. That is load-bearing: rows
  tying on the chosen column keep the name order instead of shuffling
  between frames, and a table that reorders its own ties on every repaint is
  unreadable. It also means **flipping the direction does not scramble ties**
  — the second click on a low-cardinality column (Type, Scheme, State) must
  not look like it shuffled the table at random.
- **Numeric columns sort as numbers.** ASG's Desired/Min/Max/Instances and
  Route 53's Records; the lexical `10` above `2` is silently wrong and these
  are the columns somebody sorts those tables for. So is a target group's
  **port**: the cell reads `HTTP:80` and as text `HTTP:8080` sorts above
  `HTTP:9`, so `cmp_target_groups` compares protocol then port as a number.
- **S3's Created sorts on the RAW timestamp**, not the rendered one. The raw
  values are ISO-8601 so lexical order is chronological order; sorting the
  local-time prose the cell shows would put April above January.
- **A column sorts by what the CELL shows, where the two differ.** Load
  Balancer Type orders by `ALB`/`NLB`/`GWLB`, not by the API's
  `application`/`network`/`gateway` behind it — a sort ordering by words
  that are not on screen looks arbitrary to whoever clicked it.
- **Names compare case-insensitively**, since they drift in case the same
  way `MMODAL_ENV` does and a table where `Alpha-Assets` sorts above every
  lowercase name has stopped reading alphabetically.
- **`None` sorts LAST in ascending order** (`cmp_opt_str`). `Option`'s own
  `Ord` puts it first, which would lead every ascending sort with a block of
  blank cells — the rows that say the least, at the top.
- **The Healthy/Total column sorts worst-first in three tiers**
  (`tg_health_sort_key`), so the states that are not a ratio never
  interleave with the ones that are: groups with targets ordered by the
  healthy fraction, then `no targets`, then everything with no answer
  (not requested, in flight, denied, failed). `no targets` is not the worst
  thing in the account, and `not permitted` is not a fact about the target
  group at all. It is also the one comparator needing more than the row
  itself — a group's health lives in `tg_health`, filled lazily by its own
  calls.

#### The favorite star

Every resource table carries the same favorite star the EC2 table has, as
its **first column**, clickable to toggle and sortable to bring favorites to
the top. **Headed with the word `Favorite`, as the EC2 one is** — a star in
the header is read as a decoration on whatever column follows it rather than
as a column of its own, which is exactly how it was read when it was a glyph.
`RESOURCE_FAV_W` is `COL_FAV_W` itself rather than a number that happens to
match: the two are meant to be the same column on two pages, and the width is
what lets the header be a word.

- **`resources.priority_target_groups` no longer draws a star.** It marked
  the configured priority list and was removed at the maintainer's request;
  the favorite star now holds that visual slot and means something the user
  set rather than something a config file did. The priority list still
  decides which health calls go first — only its marker went — so the
  too-broad-pattern warning is now the whole of how a bad pattern announces
  itself. `the_priority_star_no_longer_marks_a_target_group_row` pins both
  halves.
- **`AppConfig::resource_favorites` is separate from `favorites`.** That one
  is instances, keyed `account:region` because an instance id is only unique
  inside one, and the EC2 "Show Favorites" filter reads it by scope. Every
  resource id is already globally unique — an ARN carries its own account, a
  bucket name is unique across all of AWS, a hosted zone id is unique — so a
  scope would be a key with nothing to disambiguate, and mixing the two would
  put resource ids in front of the instance filter.
  - Keyed by `ResourceKind::as_str`, the **cache-key fragment**, not the
    sub-tab label — renaming a tab must not orphan somebody's favorites.
  - Compared **case-sensitively**, unlike the instance one: S3 allows
    `Alpha-Assets` and `alpha-assets` to be two different buckets, and
    folding case would let starring one un-star the other.
  - `resource_favorite.` is checked **before** `favorite.` when loading,
    since one key is a prefix of the other.
- **The star is column 0 in the SORT space only.** The tables'
  `*_COLUMN_LABELS`, `*_MIN_COL_W`, the `cmp_*` comparators and the
  `*_col_widths` overrides all stay 0-based over the DATA columns;
  `resource_header_labels` puts the star in front at render time and
  `sort_resource_rows` maps `column - 1` back. Shifting all five tables'
  arrays and every `cw(n)` in their row loops was the alternative — a much
  larger edit for the same pixels, and five more places to get an index
  wrong.
- **Ascending puts favorites at the TOP**, which is the only reason anybody
  clicks that header — and `false < true`, so the flags are compared the
  other way round. The sort stays stable, so starring one row does not
  reshuffle the rest.
- **The star is not part of the row's click response.** Starring a row must
  not also open its Details tab — the same reasoning that keeps the copy
  buttons out. It IS part of the hover highlight, since the row is one thing
  to look at even where it is two things to click.
- **The star column is fixed width and has no resize handle.** A star does
  not vary in width, and dragging an edge that cannot move is worse than
  having no edge to drag.
- **A toggle saves immediately.** A favorite the user set and lost because
  the app closed without a later save is the kind of thing that quietly
  teaches somebody the feature does not work.
- **"Show Favorites" filters the resource tables too.** The saved-filter
  dropdown is drawn in `update`, above the whole Inventory page, so it is on
  screen on every sub-tab — and picking it there used to filter the EC2
  instance list and nothing else, leaving the resource table underneath
  showing everything. That was the bug: favorites you could set and not
  filter by.
  - **The dropdown's own selected value IS the state**
    (`showing_favorites_only`), not a second bool mirrored beside it. Picking
    another saved filter or pressing Clear turns it off with nothing to keep
    in step, and the label on screen cannot disagree with what the table is
    doing.
  - **The empty note says which emptiness it is.** With the filter on and
    nothing starred, an account full of target groups reported "No target
    groups in the selected account(s)" — false, and it sends somebody to
    check their credentials. `resource_empty_note` takes `favorites_only` and
    names the filter, plus how to leave it, since the dropdown that turned it
    on sits a long way from the empty table. Loading and failing still
    outrank it: both are facts about the fetch and neither becomes less true
    because a filter is on.
- `resource_favorite_ids` reads the set once per render, not per row:
  `is_resource_favorite` walks a `Vec`, and a table of several hundred rows
  would walk it several hundred times a frame for an answer that cannot
  change mid-frame.

#### Copy buttons, and the cell that holds one

Every resource table's **Name** cell carries the Inventory table's own copy
button, and the name stays clickable.

- **Those two used to be exclusive.** `paint_copy_button` returned `()`, so a
  cell holding one had to be kept out of the row's click response entirely —
  otherwise clicking the button also opened the Details tab. On S3 that cost
  the table its most clickable column: the only way left to open a bucket was
  to click its date.
- **The row's click target now STARTS where the button ends**
  (`name_cell_with_copy`), so the two rects are disjoint. Every Name cell is
  back in the row, S3's included.
- **A flag does not work here, and the first attempt used one.** The row and
  the button shared a rect and the row's click was suppressed by a bool the
  button set — which reads correctly and never fires: **egui hands an
  overlapping `interact` rect the click ahead of a widget drawn earlier**, so
  the button never saw its own click, the flag was never set, and pressing
  copy opened the row and copied nothing. Disjoint rects is the mechanism;
  `the_row_click_target_starts_where_the_copy_button_ends` pins it and also
  asserts the flag has not come back.
- The gap between the button and the text stays part of the row: it is not
  the button, and a dead 8px stripe down the middle of the most clickable
  column is its own small bug.
- **A Name column reserves `COL_COPY_W`** in its `*_auto_widths`, or the
  button eats into the space the name was measured for and every name
  truncates early.
- The Load Balancer **DNS Name** and Route 53 **Zone ID** cells still sit
  outside their row's click response, on the old all-or-nothing rule. They
  work, and they were not what was asked for — but they are now the only two
  cells in the app doing it the old way, and the mechanism above is what
  would fold them back in.

**Source-scanning tests use `method_body`, not a fixed window.** A
14,000-character window silently stopped covering `render_target_groups` the
moment it grew past that, and the test failed on a change that was correct.
The next `fn` at the same indentation is where a method actually ends.

- **`filter::text_matches` is the shared search engine.** The
  include/exclude matching was lifted out of `apply_filters` so every sub-tab
  filters by the rules the user already types. `apply_filters` keeps its
  emptiness guard: `searchable_text` allocates per instance and an empty
  search box is the common case.
- **Every column a table shows must be in that type's `*_searchable_text`.**
  A visible column that is not searchable reads as "search is broken" — the
  exact bug the EC2 Private DNS column had.
- **S3 and Route 53 are global services and their cache keys carry no
  region** (`resources::cache_key`). A region in either lists every bucket
  once per region the user has visited. Pinned by
  `a_global_kinds_key_carries_no_region`, which lands in the phase that has
  no global type precisely so the phase that does cannot get it wrong.
- **`classify_absent` is why an ordinary bucket does not look broken.** The
  S3 API answers "this bucket has no lifecycle policy" by exiting non-zero,
  and `run_capture` turns any non-zero exit into `Err`. Absent, denied and
  broken are three different facts: reading them all as failures makes every
  bucket look broken, and reading them all as "None" hides a permissions
  hole — a bucket with no public-access block and one whose block you may
  not read are not the same thing. Denial is checked first, so a future code
  containing both is never filed as "nothing configured".
- **`FetchError::from_stderr` keeps `Absent` as a failure.** Nothing in a
  *list* call answers "nothing configured", so letting one become an empty
  list would render as "no target groups in this account".
- **The Details tab keeps several subjects open at once**, as the
  Connections page does — a strip of tabs, each with a ✖, plus Close All once
  there are two. Session state only: closing the app clears them, and the
  fetched contents would be stale anyway.
  - **State is per tab, keyed by `DetailSubject::key`** (an ARN, or an
    instance id) in `instance_details` / `tg_details` / `lb_details`. It was
    one slot per app, which is why this needed a refactor rather than a
    strip: "the volumes" is a question about a tab, not about the
    application.
  - **`VolumeResult` and `SecurityGroupResult` had to start naming their
    instance.** They carried no id at all, because there was only ever one
    place to put them; with several tabs open a reply that does not say whose
    it is cannot be filed.
  - **A reply is written only into a tab that still exists** — `get_mut`, not
    `entry().or_default()`. Closing a tab drops its state, and a reply still
    in flight must not resurrect it.
  - **Closing a tab to the LEFT of the active one steps the index back.**
    Without that a different subject slides under the selection with nothing
    appearing to happen, which is the worst kind of wrong: the panel shows
    one thing while the user believes they are looking at another.
    `closing_a_detail_tab_keeps_the_selection_where_it_was` pins every case.
  - **Re-opening a subject already open focuses its tab rather than stacking
    a second.** Clicking a row twice is how people check they clicked the
    right one; the caller still refetches.
  - **The strip's actions are applied after it is drawn**, never during — the
    loop borrows `detail_tabs`, and closing a tab inside it would mutate what
    is being iterated. The EC2 row's See Details defers the same way, into
    `pending_detail_tab`, because that loop holds `self.filtered` borrowed and
    a `&mut self` call there does not compile.
- **Detail sections are separate events**, as `VolumeResult` and
  `SecurityGroupResult` already are. A role that can describe a target group
  but not read its tags must still see everything else.
- **A stale reply cannot overwrite the open subject.** Every detail event
  checks its ARN against `detail_subject` before applying, or a reply from a
  group closed a moment ago lands in the one being read.
- **Both edges of an auth change reach these tabs**, through
  `forget_resources_for_profile`, and both matter. On **expiry** the lists
  are five-minute cached and the tables read them happily, so an expired
  session went on showing a full list of target groups as though it were
  current — stale data that looks live is worse than none. On
  **re-authentication** three things would otherwise hold the refetch back
  until somebody pressed Refresh: the cached list itself, the
  `*_list_failures` cooldown, and — the subtle one — `tg_denied_accounts`,
  which switches the whole Healthy/Total column off for an account after one
  `AccessDenied`, which is exactly what an expired token produces.
- **An unauthenticated account is a wait, not an error.** `ensure_*` skips
  it entirely, the same stance `start_port_tunnel` takes: fetching anyway
  spends an `aws` invocation to be told no and files the refusal as a list
  error the user then has to clear by hand. The tab says
  `Waiting for credentials: <account>` in **amber**, its own line rather
  than folded into the red error banner — an expired session and a failed
  call are different problems, and the first resolves itself.
- **Auth is read live from `profile_auth_infos`, keyed by PROFILE ID.**
  `AwsContext.profile` is the AWS CLI profile *name*, which
  `build_context_with_profile` resolves out of the id via
  `find_profile_by_account_id`; `ProfileAuthInfo.profile_id` is the config's
  id. **They are different strings**, and looking one up by the other matched
  nothing, reported every account as expired, and took both resource tabs
  dark — telling the user to renew credentials that were fine, while the EC2
  inventory carried on because it resolves the id correctly. The selected
  account's id is `selected_profile`; a pooled one's is the key its inventory
  is cached under.
- **An account whose profile cannot be resolved falls back to the context's
  own status, never to "expired"** (`pool_account_is_authed`). The two errors
  are not symmetric: guessing "authenticated" costs one refused call that the
  error banner then names, while guessing "expired" hides the whole feature
  and blames the user's credentials. The live answer is still preferred where
  it resolves, because a context built while the session was good carries
  `AuthStatus::Ok` long after it expired.
- **What gets thrown away is decided by field, not substring**
  (`cache_key_is_for_account`, `arn_is_for_account`). An account id is
  twelve digits and can appear inside another field by coincidence; a
  substring match would either drop another account's cache or fail to drop
  the right one, and both failures are silent.
- **The five-minute TTL is only an interval because something asks to be
  woken at it.** `ensure_*` re-checks staleness every frame, but egui draws a
  frame only when something happens — so on an idle window "refreshes every
  five minutes" quietly meant "refreshes the next time you touch it".
  `next_list_refresh` returns the SOONEST expiry among the pooled accounts and
  the table requests a repaint at exactly that offset. One stale account is
  reason enough to wake; waking early costs a frame, waking late costs the
  refresh. This is the third time this exact mistake has been made here — see
  the tunnel banner and the power status line.
- **Entering a sub-tab refetches; staying on it does not.** `last_resource_tab`
  is what tells the two apart, and it resets when the EC2 tab is shown so
  coming back counts as entering. `RESOURCE_SELECT_FLOOR` (30s) keeps flipping
  between Target Groups and Load Balancers free — with several accounts pooled
  that would otherwise be a call per account per flip — while a deliberate
  visit is still current.
- **`expire_resource_lists` backdates the entry rather than removing it.**
  Removing blanks the table until the reply lands, and a list that flashes
  empty on every visit reads as "there is nothing here". It clears that key's
  recorded failure at the same time: that is a cooldown, and it would
  otherwise hold off the very refetch the user just asked for by clicking in.
- **The resource caches are 5 minutes** (`RESOURCE_TTL`), not the
  inventory's 45 seconds. That one is short because the EC2 State column has
  to be current; a bucket does not change on that timescale. Each sub-tab
  has a Refresh button.
- **`ProcEvent::TargetGroupList` carries the cache key stamped at spawn
  time, and the handler must use it as-is rather than re-deriving it from
  `region_scope()`.** Re-deriving it on arrival reads whatever region is
  current *then*, so switching profile mid-flight would file one region's
  groups under another region's key — exactly the mixing the table's own
  key-scoped read exists to prevent.
- **The list-error state is per account, `tg_list_errors: HashMap<String,
  String>`, not a single `Option<String>`.** A note above the table names
  which accounts failed to list while the rest still show their rows — an
  `AccessDenied` in one account must not blank a pool that includes accounts
  which answered fine.
- **The columns are `Name · Protocol:Port · Healthy/Total · Path`**, and Path
  is the health check's path. Target Type, VPC and Account were dropped at the
  maintainer's request once the table had been used in anger: four columns of
  what you actually look at beat seven of what is merely true. Nothing became
  unreachable — all three are still matched by
  `elb::target_group_searchable_text`, so the search box still finds a row by
  its account id or VPC, they are all still in the detail view, and the Path
  cell's hover repeats them along with the rest of the health check. **Do not
  add a column without adding it to `target_group_searchable_text` too** — a
  visible column that is not searchable is the bug this repo already has a
  scar from.
  - The cost is real and was accepted knowingly: with several accounts pooled,
    two identically-named target groups in different accounts now look
    identical in the table. The account is one hover away, not on screen.
- **The table is ONE `egui::Grid`, header row included, inside
  `ScrollArea::both()` — built exactly like the EC2 instance table beside
  it.** That is what makes the columns line up, and it is the only thing that
  reliably does: a `Grid` enforces one width per column across every row it
  owns, so the header physically cannot disagree with the body.
  - **Two grids cannot be made to agree, however carefully.** The first
    version drew the header in its own grid above a body grid inside the
    scroll area and handed both the same width array. They still did not line
    up, because a `Grid` sizes its columns from the widest content *it* has
    seen, keyed on its own id — the array was a suggestion to each of them,
    not a shared truth. Do not reintroduce a second grid for the header.
  - **`show_rows` virtualization went with it**, and its loss costs nothing.
    It existed so the visible row range could decide which rows got a health
    call; the background tier now fetches every row regardless, so the range
    bought nothing and cost the alignment. The health scheduler's `visible`
    tier was removed at the same time for the same reason — there is no
    visible range any more, and a permanently empty tier is worse than none.
  - **Columns are sized to content and clamped** (`tg_auto_widths`), never
    divided out of the window's width. Dividing is what forced the fixed
    widths and the truncation; sizing to content plus a horizontal scrollbar
    means a long name widens its own column and scrolls, rather than
    squeezing every other column. Each column has its own floor and ceiling
    in `TG_MIN_COL_W` / `TG_MAX_COL_W`, so a tiny table still reads as a
    table and one pathological name cannot push the rest off screen.
  - **Header edges drag to resize**, as EC2's do, into `tg_col_widths`. A
    column the user has never touched keeps following its content; absent is
    not zero.
  - The denied Healthy/Total header widens by being *measured*
    (`tg_health_header(1)`) rather than against a magic constant, so the
    width cannot drift away from the string it exists to hold.

#### Row highlight and environment colour

- **A hovered row is washed over, not under.** `TG_ROW_HOVER` is painted
  *after* the row is drawn, exactly as the EC2 table paints its own: it is
  translucent so it tints rather than hides, and the row's rect is not known
  until the row has been laid out. The load balancer table unions its DNS
  cell's rect into the highlight even though that cell is deliberately not
  part of the click response — the row is one thing to look at, even where it
  is two things to click.
- **The environment's colour goes on the TAB, not on the panel** — exactly
  as a Connections tab wears it: a 2px stroke in the colour over a
  barely-tinted ground, an 8px dot inside, and the text left in the theme's
  own colour. Colouring the text fights the selected and hovered states egui
  already paints, and framing the whole panel puts a border round the one
  thing whose identity was never in question.
- **The label is a plain `Label`, never `selectable_label`.** That widget
  paints egui's blue selection block behind the text, and the Connections
  tabs deliberately do not have one: the coloured frame already says which
  tab this is, and a second highlight in a colour that means nothing here
  fights it. Selection is **weight and text colour** — `strong_text_color()`
  plus bold when active, `widgets.hovered.text_color()` on hover — and the
  whole tab is the click target, via a `scope_builder` sensing clicks.
- Three variations on this were tried before reading what the Connections
  tab actually does. **Copy it; do not invent a variation.** An instance answers exactly, from its own
  `MMODAL_ENV`, and resolves the profile through the same lookup the
  Connections colouring makes — the same box must not be two colours in two
  places.
- **A target group and a load balancer have no environment tag**, so
  `resource_env_color` reads the NAME instead: `app-dev1-tg` is a DEV1 thing.
  That is a display hint and nothing else — it colours a heading, decides
  nothing, and falls back to the account's own colour, which is always right
  about the account even when it says nothing about the environment.
  - **Longest environment wins**, or every DEV10 resource is coloured as
    DEV1 — the same hazard the `@`-mention picker records for one label
    prefixing another.
  - **The environment list comes from the colour map's own keys**
    (`<profile_id>:<env>`), so it is exactly what the legend already knows
    and there is no second list to keep in step.
  - **A hidden environment is skipped rather than matched**, so the colour
    never contradicts the Exclude Env dropdown.

#### The Healthy/Total column

`describe-target-health` takes **exactly one target group per call** — there
is no bulk form — so a whole-account fill is one call per group.

- **Only the rows on screen are asked about.** The table renders through
  `ScrollArea::show_rows`, which reports the visible range. 500 target
  groups costs about 30 calls, and only reaches 500 if somebody scrolls past
  every one, each fetched once and cached for `RESOURCE_TTL`.
- **`health_requests` is pure and tested** because every way of getting it
  wrong is expensive: without the `settled` check the table issues one call
  per visible row on *every frame*, and without `denied_accounts` a role
  that cannot read health issues one refused call per row for as long as
  somebody scrolls. `MAX_HEALTH_IN_FLIGHT` is 6.
- **A cell is marked `InFlight` before the thread is spawned**, for the
  reason `ReaperInFlight` is claimed before its spawn: two frames landing
  together would otherwise both pass the check.
- **`resources.priority_target_groups` in features.json is a preference, not
  a gate.** Configured names have their health fetched the moment the list
  lands, wherever the table is scrolled, and carry a ★ so a pattern matching
  nothing — or far more than intended — is visible. Case-insensitive
  substring of the **name**, never the ARN, whose account id and random
  suffix would match by accident. A blank pattern matches nothing rather
  than everything (an empty string is a substring of everything — the same
  trap as a blank forwards section marker), and the whole thing is capped at
  `PRIORITY_HEALTH_MAX` (50) so a pattern like `prod` cannot unbound the
  fill. It ships empty, with its example in the `_`-prefixed comment key —
  a sample value in the live key fails `defaults_check` on this tree.
- **Only `healthy` counts as healthy and the total is every registered
  target.** A `draining` target during a deploy is neither; counting it
  either way misreports the deploy. A group with nothing registered reads
  **`no targets`, in the ordinary text colour** — not `0/0`, not a dash, and
  not yellow. Having no targets is a different fact from having broken ones,
  and both are different from not having got an answer. It was an em dash
  painted yellow (it fell through to the catch-all, since the green and red
  arms both require `total > 0`), and in a column whose other states are a
  blank cell and an ellipsis that read as "the health column is not loading" —
  which is exactly what it was reported as.
- **Nothing in this column may look like an absent answer except an absent
  answer.** Blank means not yet requested, `…` means in flight; every state
  that *has* an answer says it in words or numbers.
- **The first `AccessDenied` switches the column off for that account**, and
  says so at warn level once.
- **Sim mode has no resources of any of these kinds** and the sub-tabs say
  so. Sim's promise is that it makes no AWS calls, and five fake generators
  is real work for a mode that demos none of this.

### Instance search

`filter::searchable_text` is the *whole* haystack for the search box —
instance id, Name, private IP, **private DNS**, AMI id, and every tag key and
value. A column visible in the table but missing here reads as "search is
broken": private DNS was absent, so `ip-10-1-2-3` only ever matched the few
boxes with that string in a Name tag. Add the field here when adding a column.

### Scripts menu: personal scripts, default scripts, git PAT

**Add Script** in the Scripts menu is available to **everyone**. A personal
script is a name, an optional hotkey, and a shell body; entries render below
the built-in Bastion New User / Bastion User Delete ones (which run
`create_new_user.sh` / `delete_user.sh`), each with ✏ (edit)
and ✖ (delete, with an "Are you sure…" confirm). Picking one — or pressing its
hotkey — pastes the body into the **focused connection tab** via the existing
`paste_to_connection_tab` drip-feed. No bastion dialog, no `sudo su`.

`personal_scripts.allowed_users` in `assets/features.json` gates the **git
integration only**, not Add Script:

- **Default scripts.** `personal_scripts.default_scripts` (name, hotkey, body)
  are hardcoded scripts handed to allow-listed users — e.g. a **Ctrl+1**
  "re-clone the repo" script. They show above the personal scripts, are
  read-only (no ✏/✖), and live in features.json, not config.ini. On a hotkey
  collision they win over a personal binding (`poll_script_hotkeys` checks
  them first; the editor's clash check refuses to bind their keys). Users off
  the allow-list get none, and can bind Ctrl+1 to their own script instead.
- **`{{user}}` placeholder.** `expand_script_placeholders` replaces `{{user}}`
  (and `{{USER}}`) in a body with the local OS username before pasting —
  applied to every script run, default or personal. Needed for per-user paths
  like `/home/efs/{{user}}`: the remote `$USER` is the SSM/root account, not
  the person at the keyboard, so the substitution must happen locally.
- **Git PAT prompt.** Allow-listed users are prompted for a PAT on first
  launch (and via the "Git PAT" ✏ row in the menu). Cached in config.ini.
- **Prep Terminal populates git's credential store.**
  `git_credential_store_command` enables `credential.helper store` and writes
  `~/.git-credentials` with `https://USER:PAT@<git_host>` (chmod 600), so
  `git clone`/`git pull` over HTTPS authenticate **without prompting** and it
  persists across sessions. It is self-healing: each prep drops any stale line
  for that host and re-adds the current PAT (a rotated token replaces the old
  one), preserving other hosts' lines. `git_host` defaults to `github.com`.
  Token hygiene: leading space + `HISTCONTROL=ignorespace` keeps it out of the
  remote history, the trailing `clear` wipes it off screen. The built-in user
  scripts pass `None` — they run as root and don't touch git.

**Storage in `config.ini`:** `personal_script=<b64 name>|<hotkey>|<b64 body>`
and `git_pat=<b64>`. Name/body are base64'd because the file is line-based and
both may contain `|`, `=` or newlines; the PAT is base64 — obfuscation, **not**
encryption.

**Hotkeys** need Ctrl or Alt (or a function key) — `Hotkey::is_bindable`
enforces this, since a bare letter binding would swallow ordinary typing in
the terminal. They only fire while the app owns OS focus (`ctx.input(|i|
i.focused)`), and `poll_script_hotkeys` runs before any panel so
`hotkey_consumed_frame` can suppress the key press for
`forward_terminal_key_input`.

**git auth failures re-prompt.** `looks_like_git_auth_failure` scans PTY
output for the usual rejections ("fatal: Authentication failed", "HTTP Basic:
Access denied", …) and raises the PAT dialog, rate-limited to once per 30s so a
failing `git pull` doesn't reopen it per line. After updating the PAT, click
Prep Terminal to rewrite the stored credential.

### Bastion User Restore (Scripts menu)

Restore issues a new key to a user who **already exists** — someone who lost
their PEM. It is a variant of create, not a third pipeline: `UserScriptMode`
picks between the three at the dialog/`enqueue_user_script` boundary, and
everything downstream (drip-feed, secondary mirror, SSH verification, PEM
pull, access email) is the create path unchanged. Only the run line and the
wording differ. Delete is the genuinely separate path, and the code below
`enqueue_user_script` still keys on `delete: bool` for that reason.

`create_new_user.sh --restore` differs from a plain run in these ways:

- **Refuses a user who does not exist**, before writing anything. Without it a
  typo'd username would quietly create a half-configured account instead of
  saying the name was wrong.
- **Replaces `authorized_keys`** rather than appending. The point of a restore
  is that the previous key is unaccounted for, so leaving it authorized
  defeats the exercise.
- **Implies `--force`**, since the original run left a PEM at the default path
  and refusing it would fail every restore.
- **Passes `--sudo` only when ticked.** Unticked, sudoers is untouched and an
  existing grant survives. (Restore used to never pass it.)

**Reset key and Grant sudo are two checkboxes, and either may be alone.** A
sudo-only restore (`--restore --no-key --sudo`) exists for a user who still has
their key and only needs the grant; resetting their key to give them sudo
would revoke a key that was never lost.

- **`--no-key` exits before any key work** — no `ssh-keygen`, no write to
  `authorized_keys`, no PEM copy. `configure_sudo` is the whole run.
  `the_script_supports_a_sudo_only_restore` pins that ordering.
- **The script refuses the combinations that make no sense**: `--no-key`
  without `--restore` (a new user needs a key) and `--no-key` without
  `--sudo` (nothing to do). The dialog disables Restore with neither box
  ticked (`restore_has_work`), and the run path re-checks it.
- **A sudo-only restore has no SSH test and no PEM pull** — there is no new
  key to test with. `CreateUserRun.reset_key` false routes to
  `run_sudo_verify_worker`, which asks `sudo -n -l -U <user>` on both
  bastions for `NOPASSWD: ALL` (`sudo_verify_command`). It asks sudo rather
  than testing for the drop-in file, so a file that does not parse or is
  shadowed reads as the failure it is. No access email: that is PEM-only.
- **The secondary grant is the same `sudoers_grant.sh` steps** a create
  uses, pushed whenever `grant_sudo` is set. The mirror step still runs on a
  restore and reports benign "already exists" noise, as it always has.
- The warning line under the boxes is `restore_warning`, and says whether
  the old key stops working, since that is the part that cannot be undone.

**A protected user can be deleted, but only with a second confirmation.**
`protected_users` used to make delete impossible without editing
features.json and rebuilding. It is now a confirmation: when the typed name is
on the list, Bastion User Delete shows a red line naming it and a second
checkbox — *Confirm to delete protected user '<user>'* — and the Delete button
stays disabled until **both** boxes are ticked (`delete_confirmed`). A separate
box on purpose: the everyday one is ticked on every delete and stops being
read, while this one appears rarely and names the user, which is the moment
someone notices they typed `ec2-user` rather than `ec2user`.

`begin_delete_preflight` enforces the same rule where a stale dialog state
cannot bypass it, and logs at **warn** naming the user when the confirmation is
given — this is the one delete where the record matters.

**It does not unlock system accounts.** `delete_user.sh` keeps its own
hardcoded `PROTECTED_USERS` list *and* refuses any uid below 1000, so `root`,
`ec2-user`, `ssm-user` and friends are still refused on the bastion no matter
what is ticked here. What the confirmation unlocks is the *configurable* layer:
a site-specific name added to `features.json`.

**Restore is open to every user and every username.** The menu row is ungated
(no `allowed_users` list), and `protected_users` gates delete only — it briefly
gated restore too and that was removed on 2026-08-11, because re-keying a
shared account like `ec2-user` after its PEM is lost is exactly the job restore
exists for. The consequence is real and intended: restore replaces
`authorized_keys`, so a restore aimed at a shared account revokes the key
everyone on that bastion uses. The dialog's ⚠ line says so.

Every Scripts menu row carries hover text saying what it does; the personal
and default script rows show a trimmed preview of the body itself
(`script_hover_text`), since a name like "prep" says nothing about what is
about to be pasted into a live shell.

### uid/gid allocation, and Bastion User Sync

Both bastions mount the same EFS at `/efs/home`, and **NFS authorises by
number, not by name**. An account is therefore only usable on both boxes when
its uid *and* gid are identical on both — a user whose numbers differ cannot
read their own home directory (and the key material in it) on the box that
disagrees, while whoever holds that number there can.

**`create_new_user.sh` allocates one number for both** (`pick_shared_id`),
above every id already owning something under `/efs/home` and free in this
box's own passwd *and* group. Letting `useradd` and `groupadd` choose for
themselves is what broke: they are separate allocators over separate
databases, each taking its own lowest free number, so an account came out
uid 1011 / gid 1012 — and 1011 belonged to a different person on the
secondary, which failed the mirror with `UID 1011 is not unique`. Ids at or
above 60000 are excluded from the floor because root is squashed to `nobody`
(65534) on EFS, and one file owned by it would push every future account past
65535.

**The home directory on EFS is the authority**, not either passwd file. The
files already carry the numbers that matter, both boxes see the same ones, and
they are the thing being protected. That choice is what makes most repairs
cheap: moving an *account* onto its own home's numbers is a `usermod` and
**chowns nothing**, because the files already hold the destination. Moving the
home onto the account would be the opposite — a recursive `chown` of live data.
Getting this backwards is why an earlier version refused to fix a uid mismatch
at all.

**Every create runs a pre-flight first** (`begin_create_preflight` →
`run_create_preflight`). It reads both bastions, repairs what it can, and then
picks the new user's uid/gid with `choose_shared_id` — the lowest number free
as **both** a uid and a gid on **both** boxes, above everything either has
spent on a shared home. That number is passed as `--uid`; the script's own
`pick_shared_id` is only the fallback for a run by hand, because a script can
only see the box it runs on. That blind spot is the original bug: the primary
picked its own lowest free uid, the secondary had spent it on somebody else,
and the mirror failed with `UID nnnn is not unique` after the account was half
made.

The two repairs it applies, both putting an account onto its home's numbers:

- **ADD** — the account exists on one box only. Created on the other with the
  same numbers, `-M`, so it lands on files already owned by them.
- **REALIGN** — the account exists but disagrees with its own home.
  `groupmod` + `usermod` onto the home's numbers. `usermod` refuses while the
  account has a running process, which is the right answer: renumbering out
  from under a live session leaves a shell writing files nobody owns. It
  reports that on stdout rather than failing the command, so the pre-flight
  logs the output instead of assuming the repair landed.

**Every user gets a private group: one gid per home, named after the user.**
`create_new_user.sh` guarantees it for new accounts (`pick_shared_id` hands one
number to both the uid and the gid, and the group is created with the
username), and the audit enforces it on the existing ones. `realign_command`
creates the group where a box has none — half a mirror leaves exactly that, and
`usermod -g` fails against a gid no group holds.

What it will not repair, and why:

- **SHARED-ID — two homes owned by one uid.** Unrepairable here: one of them
  must be renumbered, and *that* is the recursive chown of live data. Until a
  human settles it, whichever account holds the number can read the other's
  files. Every other verdict about such a name is suppressed, since "align to
  the home" has two answers. **This is the state the bastions are in now**,
  from the 1011 incident.
- **SHARED-ID also covers gids.** Two homes on one gid means each carries
  group access to the other's files, which is the private-group rule broken.
  Same reason it cannot be fixed here: settling it is a `chgrp` of live data.
- **SHARED-GRP — the home's gid is a shared group** (`users`) rather than the
  user's own. No account change repairs it: the home needs its own gid, and
  that `chgrp` can only be run **by the user**, since root is squashed to
  `nobody` on EFS and cannot touch files inside a 0700 home.
  A group merely *sitting* on the number because it is misplaced is **not**
  this — it gets realigned away and the second pass finds the number free, so
  it is reported as CONFLICT rather than sending someone to fix what fixes
  itself (`a_group_that_will_be_realigned_away_is_not_a_shared_group`).
- **DIFFERS** — the boxes disagree and the home is gone, so nothing arbitrates
  and neither number can be called correct.
- **CONFLICT** — the repair needs a number already spent there. Taking it
  needs `--non-unique`, which makes two people one identity on shared storage.

**The pre-flight makes two passes when one repair unblocks another.** An
account holding a number that belongs to somebody else has to vacate it before
the rightful owner can be created there, and the plan comes from a single
snapshot — so the first pass reports `CONFLICT` and the second, after the
realign, sees the vacancy. Two is enough: a repair only ever moves an account
onto the number its own home already carries, so it frees at most the one it
left. The second read only happens when something moved *and* something was
blocked, so the ordinary case still costs one round trip.

Worth keeping straight, because they look alike: **two accounts on different
boxes holding one number is repairable** — the homes still say who each of them
should be, so the wrong one is realigned and the other is then created.
**Two homes owned by one number is not** — that is `SHARED-ID`, and it has no
answer, because "align the account to its home" gives two.
`one_number_held_by_two_accounts_on_different_boxes` and
`the_shared_id_case_is_two_homes_not_two_accounts` pin the difference.

A pre-flight that cannot read a bastion **aborts the create**: creating with an
unchecked number is the failure being fixed. Anything it could not repair is
logged but does **not** block, since the new account takes a number free on
both regardless. **Restore skips the pre-flight** — the account exists and
keeps its uid.

**Bastion User Sync** (gated by `user_sync.allowed_users`, shipped `[]`) is the
same comparison as a dialog, for auditing and for repairing drift without
creating anyone. It is the one Scripts dialog that does **not** drip-feed a
terminal: it needs both account tables before deciding anything, and the
secondary's session is deferred until the primary finishes, so it goes over
`exec_remote_command` (SSM send-command) in a worker and compares in Rust —
plain data in, plain data out, and tested as such.

**The dump's in-use tables are unfiltered on purpose.** A uid held by a
*system* account still blocks a `useradd`, so `UIDU`/`GIDU` carry the whole
passwd/group table while `ACCT` carries only the managed set (a home under
`/efs/home`) and `HOMEOWN` carries the shared mount itself. Filtering them the
same way would call a number free and then fail against it.

**There is no cron.** An earlier version installed one on both bastions;
checking at create time replaces it, and is better: it runs exactly when the
answer matters, needs no root cron entry or log file on either box, and cannot
drift out of step with the app.

### Scripts dialogs select an environment, not an account

Several AWS accounts host **two environments**, told apart by each instance's
`MMODAL_ENV` tag. All three Scripts entries (create_new_user, delete_user,
Vault IAM Access) therefore select an *environment*, and narrow their bastion
dropdowns to instances carrying that tag value.

`src/script_env.rs` builds the dropdown rows as the **union** of the
environments declared in `accounts.json` (`environments: [{name, vault_addr}]`)
and those discovered from the tags in the account's inventory. (An entry can
now also carry `domain` -- `{name, domain, vault_addr}` -- see "Vault IAM
Access" for how it sets the Vault address.) Three cases that are easy to
break:

- **Declared spelling wins** on a case-insensitive collision, so a `DEV1` in
  accounts.json and a `dev1` tag are one row, labelled as the admin wrote it.
- **Rows are labelled with the environment name alone**, not `Account — ENV`.
  Two accounts sharing an `MMODAL_ENV` value therefore render identically;
  `account_id` still distinguishes them internally. **All** the Scripts dialogs
  uppercase the label via `script_env_label` — the shared Bastion New User /
  Bastion User Delete dropdown (`cnu_env`) and both Vault dialogs — so one
  environment reads the same everywhere. Display only: matching an instance to
  an environment and looking up its `vault_addr` are already case-insensitive,
  and `row.env` keeps the tag's real casing. The whole-account row is exempt,
  since it names an account rather than an environment.
- **An account with nothing declared and nothing tagged** yields one row with
  `env: ""` labelled with the *account* name, which applies **no** environment
  filter — the pre-existing whole-account behavior. Do not "fix" that empty
  string away.
- **Exclude Env (`hidden_envs`) filters the list.** An account whose
  environments are *all* excluded contributes **no rows**; it must not collapse
  back to the `env: ""` whole-account row, which would re-expose every bastion
  the user just hid. The untagged row is exempt — it has no name to match.

The environment filter is never relaxed: `bastion_combo_ui`'s fallback to the
`"bastion"` substring applies *within* the selected environment, so an
environment with no matching bastion shows an empty dropdown rather than
another environment's boxes.

**Cache.** `bastion_pair.<account_id>.<env>` in config.ini, shared by all three
scripts. Reads fall back to the legacy `bastion_pair.<account_id>` key so
existing selections survive; an empty `env` normalizes back to that key.
Because an inherited pair can name a box from elsewhere,
`retain_available_bastion` clears any id not present in the selected
environment — otherwise the dialog opens pre-aimed at the wrong hosts.

**A dropdown offering exactly one bastion preselects it**, here as in the Port
Forwards login dialog — `sole_bastion_candidate` and `sole_secondary_bastion`
are shared, so the rules under "Port Forwards: the Login dialog" hold for
these dialogs too (fills only an empty field, counts candidates *after* the
filter, and never repeats the primary as the secondary).

What is specific to the Scripts dialogs is *where* it runs: inside
`load_bastion_pair`, which all three call on open **and** again on every
Environment change. So switching the dropdown to a one-bastion environment
prefills it, rather than only the environment the dialog happened to open on.
The secondary's exclusion of the primary matters more here than for the
tunnel: a pair naming one box makes the user scripts run their commands on it
twice.

### Bastion New User: several users in one run

The Create dialog takes **N user cards** — username, one Jira ticket box and
environment checkboxes — plus a Primary / Secondary bastion dropdown pair for
each *ticked* environment (`sync_batch_bastions` keeps the pair list equal to
the union of ticked environments). The pure model is `src/create_batch.rs`:
`validate`, `expand_jobs`, `distinct_pairs`, `fail_env`, `order_report`,
`batch_summary`. Run expands to **one job per (user, environment)**.

- **Sync first, once per distinct bastion pair.** Before any user is created,
  `advance_batch_sync` runs each distinct pair through `run_create_preflight`
  once. A pair that cannot be read or synced fails that environment's jobs up
  front (`fail_env`); divergences the pre-flight cannot repair are listed in
  the summary under **"Left unrepaired:"**.
- **Jobs then run strictly serially** through the existing create path,
  driven by `advance_create_batch` every frame. Serial because uid allocation
  is the whole reason for the pre-flight: each job still runs its own
  pre-flight, which picks its uid from a fresh read, so parallel jobs would
  choose the same number.
- **No per-job popups.** The ending of each job is captured at
  `show_script_result` (`record_batch_result`). A job that ends with no report
  at all is recorded as **failed** ("ended without a report"), never skipped.
- **Other Scripts runs.** The batch waits for / refuses while any other run is
  in flight (`other_scripts_run_in_flight`), and Restore, Delete and Vault IAM
  refuse while a batch runs. **Cancel queue** drops the queued jobs; the
  running job and a running sync still finish.
- **The summary** (`finish_create_batch`) lists **FAILED jobs first, in red**,
  then successes; when any failed the title reads `Users Created - N FAILED`
  and the headline line is red (an egui window title is not coloured). A
  queue cut short says `N of M created`, counting the cancelled jobs, and a
  batch cancelled before any job reported (during the sync phase, say) says
  **`No users created`** as a failure, never a green "All 0 created".
- **A job whose terminal tab is closed mid-run is failed, not waited on.**
  Its worker ends without a report, so `batch_job_tabs_closed` /
  `drop_batch_job_with_closed_tabs` drop the run and its queued steps and
  record it failed; otherwise the batch, and every other Scripts run behind
  it, would wait until restart. Single-user runs are unchanged.
- **A batch job's email never touches an open popup.** Its result is
  captured, so whatever popup is open belongs to someone else; the email
  still starts and its outcome goes to the log only.
- **Closing the app mid-batch drops the queue and the summary silently.**
  Accounts already made stay made; nothing records the rest.

Limits, accepted deliberately: an own PEM is offered only for a single job;
the Jira ticket-vs-person check runs only for one user in one environment
(batches shape-check tickets only); the manual **Send Email** button and PEM
path are not offered for batch jobs (the automatic access email still runs).
**Nothing here has been verified against live bastions** — the model is
unit-tested and the driver is covered by source scans.

### Vault IAM Access (Scripts menu)

`src/vault_iam.rs` builds the commands that create a Vault policy and an AWS
auth role bound to an IAM role; the GUI file holds only the dialog and the
run/verify wiring. Gated by `vault_iam.allowed_users` in features.json
(`["*"]` shipped; the `Default` is empty so a malformed file fails closed).

Unlike the user scripts it runs on the **primary bastion only** — Vault is a
shared server, so a second identical write is redundant — and as the
**logged-in SSM user**, with no `sudo su`, since Vault authenticates by token.
The secondary is used only if the primary session won't open.

Three things that will silently break if changed:

- **The verdict sentinel is assembled at runtime** (`then v=OK; else v=FAIL;
  fi; echo "__VAULT_IAM_${v}__"`). The shell echoes every command before
  running it, so a literal `__VAULT_IAM_OK__` in the command line would make
  the screen scan match the echo and report success no matter what Vault did.
  `parse_verdict` checks FAIL first, and a missing marker is `Unknown` —
  never treated as success.
- **The policy body ships base64-encoded**, like create_new_user.sh, so
  multi-line HCL survives the line-at-a-time drip-feed.
- **The token ships base64-encoded too**, with the export sent under a leading
  space + `HISTCONTROL=ignorespace` and a `clear` immediately after — before
  the read-back output, so the verification stays readable. `clear` only wipes
  the visible screen; the encoded value can remain in that tab's scrollback,
  the same tradeoff the git PAT flow accepts.

ARNs are validated rather than escaped: anything containing quotes, `$`,
backticks or whitespace is rejected, since it is interpolated into a
double-quoted shell argument.

`vault_addr` resolves via `accounts::vault_addr_for`
(`vault_addr_in_with_user`), most specific first:

1. the environment's declared `vault_addr` in accounts.json (an override),
2. `https://vault.<domain>:8200` from the environment's declared `domain`
   (`default_vault_addr`, `DEFAULT_VAULT_PORT`); a domain `clean_domain`
   rejects is treated as absent and falls through -- an invalid domain is
   never turned into a URL,
3. the user's own (Manage Accounts / config.ini) address for that environment,
4. the account-level `vault_addr`,
5. blank.

Levels 1-2 are both the declared environment level, so a declared domain beats
a user's address for the same environment, as a declared address always has.
`env_has_vault` stays thin over the same resolver. The Manage Accounts and
new-account wizard lists show this **effective** address, not the raw field,
so a domain-only environment does not read "(no Vault)". `ProfileConfig` is deliberately not extended with
it; it flows into config.ini persistence and the tab UI, neither of which needs
Vault settings.

**Vault IAM Delete** is the same modal with a `delete` flag (the ARN and
policy-body boxes are hidden), driven by `VaultIamDeleteRequest`. It runs
`vault delete auth/aws/role/<name>` + `vault policy delete <name>`, lists what's
left, and its verdict test is the **negation**: OK means neither object reads
back. Both requests share `connect_steps` and `verdict_step`, so the token
hygiene and the marker mechanism cannot drift between them — keep it that way.

Its gate is `vault_iam.delete_allowed_users`, which **ships empty and is ANDed
with `allowed_users`** (`vault_iam_delete_enabled_for`): being able to create
must not imply being able to delete. The delete always removes the policy too,
so pointing it at a policy shared by another role takes that role's policy with
it. Deleting something already absent is fine — the verdict checks end state,
not the delete's exit code.

### Vault Health Check (Scripts menu)

`src/vault_health.rs` (pure: commands, parsing, verdict, report) plus the
dialog and run wiring in the GUI. Gated by `vault_health.allowed_users` in
features.json (`["*"]` shipped = everyone, by the maintainer's decision, as for
`vault_iam`; `Default` is empty so a malformed file fails closed). Spec:
`docs/superpowers/specs/2026-10-20-vault-health-check-design.md` (gitignored).

- **Environment + Vault 1 / Vault 2, no primary/secondary.** Either box can be
  the leader, so the dropdowns are just two picks. Both list only *running*
  instances in the selected environment tagged `ApplicationName=vault` (key
  exact, value case-insensitive) — `vault_instances`. Vault 2's list excludes
  Vault 1. A lone candidate is preselected into an empty field only.
- **Visible tabs, like Bastion New User.** One SSM tab per box, concurrently:
  `sudo su`, `PREP_STEP_SENTINEL`, the health one-liner, `docker ps`, then a
  done marker. Read-only (pinned by `the_steps_are_read_only`). `sudo su` is
  needed because `docker ps` needs root.
- **The marker is assembled at runtime** (`m=DONE; echo "__VAULT_HEALTH_${m}__"`)
  and every result is matched as an **exact line**: the shell echoes each
  command line, and the one-liner's own text contains `OVERALL: HEALTHY`, so a
  substring match reads the echo as a result (`command_echo_is_not_a_result`).
- **The whole buffer is read, scrollback included** (`full_screen_text`).
  `screen().contents()` is only the visible rows, and ~40 lines of health
  output does not fit a short window. The user's scroll position is restored.
  **Wrapped rows are joined back into one line**: `rows()` returns each visual
  row separately, so on a window narrower than the ~138-column `docker ps`
  table the header and the `vault` row were split and a healthy pair read as
  having no vault container. (A resize mid-output can still split a line that
  was on screen at that instant — rare, accepted.)
- **Every run has a nonce** (`vault_health::steps(nonce)`). The tab is reused
  (`ensure_bastion_session`) and keeps the previous run's output, so results
  are read only from after *this run's* runtime-assembled start marker, and
  the done marker carries the same nonce. Without it a re-run whose steps
  never executed (the tab sits in `less`, `sudo` wants a password) read the
  last run's healthy output back — a false "healthy".
- **Healthy means all of:** exactly one leader and one follower (each judged
  from its **own** `is_self` / `standby`, never from which dropdown it was
  picked in), both `OVERALL: HEALTHY`, identical `version` (exact string), the
  `vault` container Up in `docker ps` (name matched exactly — `vault-agent` is
  not it). Anything unread is a problem, never success.
- **The popup does not wait for ever.** It shows when both tabs finish, or
  `VAULT_HEALTH_GRACE` (120s — a fresh session can spend 45s waiting for its
  login prompt) after the first one did, or from the start when one box never
  opened, or at
  `VAULT_HEALTH_CAP` (5 min) overall (`vault_health_due`). A box that never
  opened, died, or was closed is reported "no result", not skipped.
- **`abort_script_run` leaves the other box alone.** A dead Vault session marks
  its own slot done and returns before the whole-run teardown, which would
  otherwise drop the other box's queued steps and replace the report with a
  "Session Failed" popup.
- Only one Scripts run is in flight: starting a health check while a create,
  Vault IAM, delete or another health run is going is refused with a status
  line, and the whole-run teardown in `abort_script_run` clears
  `vault_health_run`. **The reverse is not enforced** — the other runs do not
  check for a health run before starting.
- The dialog clears Vault 1 / Vault 2 picks the dropdowns stop offering, every
  frame (`clear_unoffered_vault_picks`).
- **Target group check.** A worker thread (`start_vault_target_group_lookup`)
  lists the account's target groups and finds the one with **both boxes
  registered, by instance id** — not by name (`find_vault_target_group`;
  groups named `vault` are asked first and at most `MAX_TARGET_GROUP_CHECKS`
  (60) are read, since the API is one group per call). Rules
  (`judge_target_group`): the leader must be `healthy` there and the follower
  must **not** be; with no clean leader + follower pair the minimum is one
  healthy and one not. A group that cannot be found or read is a **problem**,
  never a pass. The popup waits for the lookup (the 5-minute cap still ends
  it). `build_report` skips the check; the GUI calls
  `build_report_with_target_group`.
- **Docker uptime.** The healthy message shows each box's container uptime
  (`vault_uptime`, parsed from docker's `Up 33 hours` words). A container Up
  `FRESH_UPTIME_SECS` (120) or less turns the popup red ("Healthy (just
  started)") without making the pair unhealthy.
- **The `docker ps` table is read as a token stream** (`vault_up_row`), rows
  split on the 12-hex container id, so hard line breaks anywhere cannot hide
  the `vault` row.
- **Not yet verified against live Vault boxes** — the parsing is tested on
  fixtures shaped from real screenshots, and the dialog/run wiring on source
  scans, not on a real SSM session.

### Fix Duplicate UUID (Scripts menu)

`src/fix_uuid.rs` (pure: bundled script, command, output verdict) plus the
dialog/worker in the GUI. Runs `assets/scripts/ec2_fix_duplicate_uuid.sh` over
SSM on every running instance matching an account + id / name /
`ApplicationName` search (an `ApplicationName: x` button aims at the whole
group, exact match). AMI-derived secondary volumes share the root disk's XFS
UUID / vfat ESP ID, which can make `root=UUID=` resolve to the wrong disk.
Design: `docs/superpowers/specs/2026-12-03-fix-duplicate-uuid-design.md`.

- **Two-key gate, shipped closed:** `duplicate_uuid.enabled` AND a named user
  in `allowed_users` (`"*"` NOT honoured). The entry is hidden otherwise; the
  dialog and worker re-check `fix_uuid_enabled`. Its log source (**Fix
  Duplicate UUID**) is visible only to users named on the list.
- **Check, then Apply.** Check is the script's dry run. Apply is armed only by
  `fix_uuid_apply_armed`: a finished Check of exactly the current target ids
  that found a duplicate (`fix_uuid_check_ok`: every host answered, one has a
  duplicate), the tick, nothing running. Changing account/search clears the
  results and the tick; a finished Apply clears both so it needs a new Check.
- **Empty search targets nothing**, never "the whole account".
- **A result is read from the script's own `Duplicates found: N changed: M
  failed/skipped: K` line.** No line (cut-off output, SSM error) is `Failed`,
  never clean. `failed/skipped > 0` is "needs attention", never ok.
- **The command decodes the script to a temp file and runs it with stdin on
  /dev/null** (`fix_uuid::command`), not `| bash`: `dnf`/`xfs_admin` read stdin
  and would swallow the rest of a piped script.
- One `exec_remote_command` per host, up to 8 at a time, never retried.
- The script was repaired from a paste (curly quotes, header lines missing
  `#`); `the_bundled_script_has_no_curly_quotes` guards that.
- **Not verified against a real instance** (needs your username on the list,
  a rebuild, and a box with a duplicate disk).

### Cassandra Cert (Scripts menu)

Renews the keystore cert on selected Cassandra nodes (`cassandra.sh`, dry run
first, then stage-only), restarts or schedules the restart, or rolls them back
(`cassandra_rollback.sh`). A restart is an outage for the nodes restarted.

**Two-key gate, shipped closed.** The entry shows only when
`cassandra_cert.enabled` is true AND the OS user is on
`cassandra_cert.allowed_users` (`cassandra_cert_enabled_for`); the shipped
features.json has `enabled: false` and an empty list. The menu entry is hidden,
not greyed, and `render_cassandra_dialog` re-checks the gate every frame. The
gate's startup line goes to the Cassandra log source, never to the shared
`gates:` line (which everyone reads).

**The Cassandra log source** (`LogSource::Cassandra`) is visible only to users
**listed by name** in `cassandra_cert.allowed_users` (`is_listed_user`);
`"*"` does not open it, the same rule as every other gated source. So a
wildcard-only user gets the feature without seeing its log lines.

**Where the logic lives.** `src/cassandra_cert.rs` is pure (node parsing,
sets, selection assessment, openssl/preflight parsing, verdicts, the stability
watch, `LastRun`, and the Apply / Confirm rollback gates `apply_enabled` /
`rollback_confirm_enabled`, plus the schedule record and time rules). `src/cassandra_flow.rs` is the orchestration over
an `exec` closure (instance id, command, timeout -> output), tested with a fake.
The GUI is thin: `CassandraDialog` state, `render_cassandra_dialog`,
`start_cassandra_job` / `run_cassandra_job` and `poll_cassandra_events`.

**Sets are the hundreds digit** of `cassandra-NNN` (`001-099` is Set 0xx,
`100-199` Set 1xx...), from the name only. One cert serves a whole
environment, so selecting across sets, or every node of several sets, shows
red nodes / "You selected every node in N clusters" and needs a tick.

**Stale results never arm a restart.** The dialog stores the selection a dry
run / preflight was started for; Update cert needs the dry run's selection,
and Confirm rollback the preflight's, to equal the ids the result carries and
the current selection, plus no running job and (when needed) the cross-set
tick. Changing the selection clears every result and tick; a click re-checks
the gate before building the job. One dry run arms one stage (Update cert),
and one preflight arms one Confirm rollback; the restart after a stage is
gated separately (`restart_now_armed`, below).

**Stage, then restart: Update cert never restarts.** The flow is Dry-run
(read-only) -> Update cert -> per node **Restart now** / **Schedule restart**
(and "for all nodes"). Update cert runs `cassandra.sh --no-restart` on every
selected node (`ApplyInput.restart: false`, each node ends `NodeStatus::Staged`;
it backs up the old stores as `<keystore>.bak.<TS>`). The old restart-all
outage checkbox is gone. `cassandra_flow::restart_nodes` does restart + watch +
verify (the watch polls `systemctl is-active` until each node has been
continuously `active` for `restart_stable_secs` or fails at
`restart_ceiling_secs`), or watch + verify only when `issue_restart` is false
(used after a scheduled restart, where cron issued the restart).

**One failed node means nobody restarts -- now by gating the buttons.**
`CassandraDialog::restart_now_armed()` needs nothing running, a non-empty
`before` (the dry run's certs), `staged_selection` equal to the current
selection, every node `Staged`, and **no `node_results` entry that is a
problem** (`describe_apply_status(..).0.is_problem()`: RestartFailed,
DidNotStabilise, NotRenewed, Flagged, Unverified) -- once one node's restart
went wrong the others get no Restart now or Schedule restart, only the Roll
back shortcut. A selection change, an environment reload or ForgetStuck clears
`staged_selection`, so a stale stage never arms a restart; so does cron taking
over (`schedule_took_over`: when a schedule record is saved, and again on
Confirm complete, which also marks each node's checked outcome in
`node_results`), so nodes cron restarted are never offered Restart now again
until a new Dry-run + Update cert. Restart now is also off while a Schedule
restart window is open for the same environment, and the Schedule submit
drops any node that already has a `node_results` entry (refusing when none is
left), so no node gets a manual restart and then a cron one. Why: nodes on different certs cannot talk to each other. Restarting
one at a time leaves the cluster on mixed certs until the last is done (the UI
says so); Schedule for all nodes moves them together.

**Scheduling a restart** (`assets/scripts/cassandra_schedule.sh`:
`--at EPOCH | --cancel | --show`) writes one cron file,
`/etc/cron.d/cassandra-cert-restart`, root-owned 644. The name uses hyphens
only: Debian ignores `cron.d` names containing dots. The node converts the
epoch with its own `date`, so its timezone cannot shift the hour. The job
always `rm -f`s its own file first and restarts only within an hour after the
scheduled epoch (`%` is written `\%`), so a stale file can never fire a year
later. `--at` refuses an epoch under 60 s ahead; the app is stricter
(`validate_schedule_time`: 2 minutes .. 60 days, `MIN_LEAD_SECS` /
`MAX_LEAD_SECS`) because cron has no year and a far date would match an earlier
anniversary.

**Persistence: `config.ini` key `cassandra_schedule.<account>.<ENV>`** holds one
JSON line (`ScheduleRecord`: `when`, `state` Scheduled / Checking /
AwaitingConfirm, `nodes` with the dry run's raw openssl text as `before_cert`
so the comparison survives an app restart, and `domain`). It is written only
after EVERY node confirms -- except the orphan records below. A partial first-time failure undoes the nodes that
took it and writes no record; a failed Reschedule cancels EVERY node in the
record (`cassandra_schedule_undo`: a node that took the new time lost the old
one, so cancelling only those would leave the rest to fire alone) and clears
the record only when the whole cancel confirms
(`cassandra_cancel_clears_record`); a failed Cancel keeps the record.

**Orphan records: a cron job no record covers is never left invisible.** Three
paths could leave the job on nodes with no record (so no notice, no checks,
and Dry-run / Update cert / Confirm rollback not refused): the undo of a
failed first schedule that cannot reach every node, a late `Scheduled` (or
`Failed`) from a Schedule job that was forgotten as stuck
(`cassandra_forgotten_schedules`, keyed by job id), and a Schedule job that
ends in `Failed` part-way. Each saves a `ScheduleRecord`
(`cassandra_orphan_record`: state Scheduled, the attempted time, every node
that MAY hold the job, `before_cert` where known) through
`cassandra_save_orphan_record`, which **never overwrites an existing record**
(`cassandra_put_orphan_record`) and puts a line on the status bar. The notice,
the Cancel chip (which retries the removal) and every refusal come back; a
cancel of a node with no cron file still succeeds. A failed Reschedule keeps
the live record it already has. Cost, accepted: a record may name a cron job
that is not really there, and the user cancels it.

**Cancel says whether it removed anything.** `--cancel` prints
`__CC_SCHED_NONE__ removed` or `__CC_SCHED_NONE__ absent`
(`cassandra_flow::CancelOutcome`; a bare `__CC_SCHED_NONE__` reads as Absent,
the safe side). When a user Cancel of the live record confirms everywhere but
a node was **absent** once the lock window had begun, that node's job may
already have run (it removes its own file first): the record is kept for
exactly the absent nodes (`cassandra_record_kept_after_cancel`) and the user
is told "<node> had no restart queued (it may already have run): the checks
will still run", so the checks and Confirm complete take over. An absent file
earlier than that cannot be a fired job and the cancel clears normally.

**While a record exists** Dry-run, Update cert, Restart now, Schedule restart
and Confirm rollback are refused (`CASSANDRA_SCHEDULED_REFUSAL`: re-staging
would change the keystore under the queued restart). Confirm rollback is
refused because a rollback swaps the keystore and restarts, and the queued
cron would then restart a second time; the read-only Roll back preflight
stays open.

**Top bar and monitor.** Each scheduled environment gets a Reschedule / Cancel
chip right of Close All, live only while state is Scheduled and now <
`when - CASSANDRA_SCHEDULE_LOCK_SECS` (120 s, = `MIN_LEAD_SECS`;
`cassandra_chip_actions`, and `cassandra_reschedule_allowed` re-checks the
same rule on submit and every frame the window is open). The lock exists
because cron fires on the minute (up to 59 s before `when`) and an SSM round
trip takes seconds: a last-second Cancel could report success over a restart
that already ran, and a last-second Reschedule could queue a second outage. A
Cancel click refused because another job runs is said on the status line
(`self.message`), not only in the log. The flashing yellow notice is not
dismissible for the life of the record, and is phase-aware
(`cassandra_notice_text_for`): before the time it names the restart time;
after it, "checks waiting for credentials" / "checks waiting (credential
status unknown)" / "checks starting" / "checks failed, retrying", then
"checking the nodes" and "checks finished - confirm in the Scheduled restart
window". When an account's auth status cannot be resolved at all
(`cassandra_account_auth_state` is `None`), the wait log line says so rather
than implying expired credentials. `cassandra_schedule_rows` is
UNGATED on purpose: a live cron restart must stay visible and cancellable even
if the user relaunched without Cassandra Cert access; only Reschedule is gated.
The monitor, checks and confirm window are gate-independent.
`poll_cassandra_schedules` starts watch-only checks (`CassandraJob::WatchScheduled`)
at `when + CHECK_GRACE_SECS` (60 s, cron fires on the minute and Cassandra
takes a moment to go down) once `schedule_phase` says StartChecks. It waits for
auth (logged once per change) and never fails for it. A failed check returns
the record to Scheduled with a 60 s backoff (`CASSANDRA_WATCH_RETRY`); records
left in Checking by a closed app are reset to Scheduled at launch. The
"Scheduled restart" window has no close button, shows pass/fail per node, a red
summary when any node is a problem, and Confirm complete removes the record.

**Markers, because exit codes are discarded.** `exec_remote_command` drops the
command's exit status, so every bundled script runs through `invocation`,
which prints `__CC_RAN__` as the script's first statement and appends
`__CC_RC__<rc>`. A missing marker (cut payload, no base64, timeout) is a
**failure**, never success.

**The payload: minified, byte-checked, one POSIX line.** `invocation` first
runs the script through `minify_script` (drops comment-only and blank lines
and trailing whitespace; heredoc bodies are copied verbatim; a `#` that is not
a line's first non-blank character is never touched), prepends the
`echo __CC_RAN__` line (`payload`), and base64-encodes it. The wrapper decodes
into a `mktemp` file and runs `bash "$f" <shell_quote'd args>` only if the
file's byte count equals the payload's; otherwise it prints `__CC_TRUNC__`
with rc 97 (96 if `mktemp` failed), so a cut payload never runs, not even its
sentinel. The temp file is removed on every path. Scripts run from a temp
file (`bash <file>`), so `$0` is that path. Why minify: the renew
send-command was 32,527 chars, over the 32,767-char Windows CreateProcess
limit once the `aws ssm send-command` arguments are added; minified it is
24,847, leaving ~7.4k of headroom. The budget test
(`the_renew_invocation_fits_the_windows_command_line_budget`) holds it to
26,000; if it fails, minify more or switch `ssm_send_command` to
`--parameters file://` (do not just raise the budget).

**Post-restart verification waits for the port.** `systemctl is-active` says
`active` as soon as the process is up, well before the native transport
(9142) listens, so every node that reached Stable has its served cert read
by `read_cert_retrying`: every 5s until it parses, `VERIFY_DEADLINE_SECS`
(180) pass, or `exec` fails twice in a row; a node still unreadable then is
Unverified in both flows (a rollback's WrongCert means a cert was read and is
not the old one). Apply and rollback both use it;
the dry run and the unselected-node consistency read stay single reads.

**Rollback preflight** (read-only) gives each node one of three results:
Restorable (a backup that opens with keytool, is readable, has matching
ownership, holds the very cert being rolled back to (same expiry; serial
compared when both are known), and there is room for the safety copy),
Nothing to roll back (no
backup, but it already serves the old cert; skipped, no restart), or Blocked
(which disables Confirm rollback). The rollback first saves the node's current
stores as `<keystore>.rollback.<TS>`, then restores, then the same
simultaneous restart and watch. It restores files only and does **not**
revert the SSM parameters.

The cert rolled back to is the last update's pre-update capture (`LastRun`)
when there is one; otherwise it is inferred (`infer_old_cert`) from the
backups CHOSEN on the nodes (each node's newest unless picked otherwise),
recomputed on every chooser change. A chosen backup holding any other cert
(e.g. `.bak.T1` after two updates, when the old cert is in `.bak.T2`) or
whose expiry keytool could not read is Blocked, so it cannot restart a node
onto a cert that only shows as wrong after the outage. The preflight runs
keytool with `-J-Duser.timezone=UTC` so `date -u -d` can parse its dates.

**Truststore.** The app never passes `--with-truststore`, so app-driven runs
leave no truststore backup and rollback's truststore branch applies only to
backups made by hand. With internode encryption sharing the keystore, the
untouched truststore must already trust the new chain; an issuer change
shows as Flagged after the restart.

**Parameters are read with `describe-parameters`, never `get-parameter`**:
only `LastModifiedDate` is needed, and a value must never be fetched.

**The domain comes from `accounts.json`.** Each environment entry there
carries `"domain": "dev1.example.net"` beside its `name`
(`accounts::domain_for` / `declared_domain_for`). `$env_domain` in the four
`parameters` templates expands to that domain **exactly as written** --
trimmed, one trailing `.` dropped, case preserved, nothing appended -- so a
template reads `/cloudplatform/account/certificate/$env_domain/...`. The same
domain is **always** passed to `cassandra.sh` as `-d <domain>`, so the
script's own autodetect (and its hardcoded `DOMAIN_SUFFIX="dev1.net"`) is no
longer relied on; with `-d` the script's CN check compares `*.<domain>`
case-sensitively, so write the domain as the cert's CN has it.
`cassandra_cert.domain_suffix` is **gone** -- it existed only because the
domain was unknown. The check is `cassandra_domain` in the GUI over
`cassandra_cert::domain_arg` / `valid_domain_token` (alphanumeric first, then
alphanumerics `.` `-`, at most **253** chars: a whole DNS name, not one
63-char label).

- **No domain, no update.** An environment with no `domain` (or a blank one)
  shows a red line in the dialog header -- `this environment has no domain in
  accounts.json: add a "domain" to its entry` -- and Dry-run and Update cert
  show the same line and start nothing (as does opening Schedule restart). An invalid domain is refused the same
  way, naming it and the rule. The header shows `Domain: <domain>` otherwise.
- **Rollback and preflight do not need it** and keep working without one.
- **Manage Accounts environments never have a domain**: they carry a
  `vault_addr` only (config.ini is not extended), so Cassandra Cert shows the
  "no domain" line for them.

**No automatic rollback, ever.** A failed or unverified node shows a Roll back
shortcut that only starts the read-only preflight.

**One job at a time, each with a generation id.** `cassandra_inflight`
records the running job (generation id, account, environment, kind, start
time); a second start is refused with a notice and takes no id. Ids come from
`cassandra_next_job_id` (starting at 1, only growing), and every event the
worker sends carries its job's id (`ProcEvent::Cassandra(id, event)`).
`cassandra_settle` accepts an event only when its id is the in-flight job's;
anything else is a **stale** event from a forgotten job and is logged under
the Cassandra source as "late event from a forgotten job J<id>: ..." (a late
`Applied` / `RolledBack` keeps its per-node lines) and changes nothing: not the
in-flight record, not the pending run, not the dialog, and no `LastRun` is
saved. Without the id, a forgotten job's late terminal event would end the
next job's record and take its pending run, letting a second restart job
overlap it on the same nodes. Accepted events are applied to the dialog only
when it is on the job's own environment (`cassandra_event_applies`); the
`LastRun` is recorded for the job's environment either way. A job still
running more than `restart_ceiling_secs` + 10 minutes offers "This job looks
stuck - forget it", which clears the record, the pending run and every dry run
/ preflight result and approval in the dialog (nodes may be mid-restart and
must be checked by hand).

The gates are built from the dialog's own fields, each in one place, and the
button state and the click re-check use the same predicate:
`apply_gate` / `apply_armed` for Update cert (a stage: it restarts nothing),
`rollback_gate` / `rollback_armed` for Confirm rollback, and
`restart_now_armed` for Restart now and Schedule restart. A start only
replaces what the dialog shows once `start_cassandra_job` admitted it.

**Open items.** `nodetool drain` is not run before the restart. (The old
open item -- `$env_domain` being the lowercased environment name, unconfirmed
against the SSM paths -- is resolved: it is now the declared `domain`.)

Build status for this feature: `cargo test --features gui` measured
2026-10-12 on `cassandra-restart-scheduling` (after the final review fixes)
at 1144 lib + 3 CLI + 733 GUI, 0 failed. Test builds carry 3 pre-existing warnings (1 lib duplicated
attribute, 2 GUI unneeded `mut`); the plain GUI build and the Windows
release cross-compile (`x86_64-pc-windows-gnu`) each show 1 GUI unused-`mut`
warning and finish. The real-shell wrapper tests run under `bash`
and `sh` and skip with a printed reason when `bash` is missing.

### fed_auth: one inaccessible account used to stand the refresh down for good

`fed up` is ONE command for every account a user holds, so an account they
have lost access to fails the whole run. After `retry_window_secs` the
refresh stands down into `FedState::Stalled` — and `fed_expiry_trigger`
returned `None` on that state before reading anything, so **the 24-hour
expiry of every good account never started a run**. The app worked, stalled
once, and a day later everything was expired with nothing trying. Restarting
"fixed" it only because `fed_state` is in memory.

- **A stand-down is broken by an expiry we have NOT already tried for**
  (`fed_auth::stall_break_reason`). That gate is the whole safety property:
  without it a stood-down refresh starts a run every `retry_interval_secs`
  for as long as that account stays expired.
  - **What guarantees no spin is a same-frame property, not "the account is
    always in the set".** `fed_expiry_trigger` and `start_fed_run` read the
    same `self.fed_expired_profiles` inside one `poll_fed_auth` call, with
    no mutation between them — the set is recomputed once at the top of
    that function, on a 2-second throttle, and `fed_expiry_trigger` takes
    `&self`. So **any expiry set that breaks a stand-down is in
    `fed_last_attempt_expired` before the next poll**, and cannot break the
    next one.
  - The weaker reading — "`fed_last_attempt_expired` is cleared only on
    success and a stand-down only follows a failure, so the inaccessible
    account is always in it" — does **not** hold. `start_fed_run` captures
    whatever the set holds at that moment, so a stand-down whose run was
    not expiry-triggered (the Retry button pressed while nothing is
    expired) lands in `Stalled` with `fed_last_attempt_expired` **empty**,
    and the bad account expiring then fires a run. That is bounded rather
    than a spin — that run captures the set, so the next stand-down
    converges, costing at most one extra retry window — but it is not the
    property to lean on.
- **Any run started from a stand-down gets the FULL retry window** — the
  new-expiry one, the prompt's Yes, and the dropdown's. An earlier draft
  sent it straight back to `Stalled` on the grounds that `fed up` refreshes
  the good accounts on attempt 1 and the rest is noise. It is not noise: a
  Jitney request is often auto-approved within one to two minutes, which is
  exactly what `access_retry_interval_secs` (30) exists to catch.
- **The prompt names the account by what `fed up` LEFT EXPIRED**, read
  fresh from the credentials file at the moment of standing down — never
  parsed out of `fed`'s output, whose patterns this module's own docs admit
  are best-effort, and never from `fed_expired_profiles`, which is on a
  2-second throttle and can still name accounts the run has just fixed.
- **It shows `fed`'s own error line verbatim.** A stand-down caused by a
  network or Okta problem is not an entitlement problem, and that line is
  the only thing on screen saying the Jitney question is the wrong
  question.
- **Dismissing keeps the line, in grey.** Clearing drops the alarm, not the
  fact — a state with no indication at all is how a feature comes to look
  dead, which this file records three times over for the reaper watcher.
  Grey rather than amber: amber here means "retrying, it usually fixes
  itself", and a stand-down is precisely not retrying.
- **The arming is spent on the first pick** (`take_armed_retry`). A
  dropdown is clicked through casually and each run can open an Okta
  device-authorization browser window; one acknowledgement buys one run,
  and a fresh stand-down raises the prompt again.
- **Nothing here is new machinery for the re-auth reset.**
  `poll_credentials_changes` already watches the credentials mtime every
  second and, on a profile moving unauthenticated -> Ok, reloads its cache,
  calls `forget_resources_for_profile(pid, "auth restored")` — which is what
  clears `tg_denied_accounts` and the `*_list_failures` cooldowns — and
  forces a refresh. Losing access again re-enters `handle_profile_expired`.

### cfg gates for imports

Test-only imports (`std::process::{Child, Command, Stdio}`) are gated with `#[cfg(test)]` to avoid unused-import warnings on both Linux native and Windows cross-compile targets. Similarly, `shell_plan()` is `#[cfg(test)]` since it's only used in tests.

## Key directories

- `src/` — Rust library and binaries
- `src/bin/ec2_manager_gui.rs` — GUI binary (requires `--features gui`)
- `scripts/` — Build and test helper scripts
- `dist/linux/` and `dist/windows/` — Release artifacts
- `windows-vm/smoke/` — Windows VM smoke test harness

## Smoke tests

```bash
# Shell script assertion tests (run locally without VM)
./scripts/test_run_windows_gui_smoke_test.sh
./scripts/test_windows_gui_smoke_compose.sh
./scripts/test_run_windows_vm_test.sh

# Full Windows VM smoke test (requires Docker + KVM)
./scripts/run_windows_gui_smoke_test.sh
```

The Windows smoke test uses PowerShell (`default_terminal=powershell`) in the guest VM.

## Troubleshooting

### Bastion create "fails on the secondary" — account MISSING, group present

Symptom: the create finishes, the SSH test fails, and `create_diagnostics.sh`
reports `account : MISSING` on the secondary while `group : <user>:x:NNNN:`
exists. The `home`/`keydir`/`authkeys`/`userpem` lines are absent too — not a
separate fault, they come from a `sudo -n -u <user>` block that cannot run
without the account. `sudoers` may still be listed: it is written by four
**separate** GUI steps (`sudoers_grant.sh`), so its presence proves nothing
about whether the mirror got as far as `useradd`.

That state means `groupadd` succeeded and `useradd` did not, in
`secondary_mirror.sh`. Both used to run under `2>/dev/null || true`, so the one
sentence naming the cause was discarded and the step reported only
`secondary: FAILED to create <user>`. They now report a real failure (non-zero
exit) and still swallow the benign `GROUP=100` / skel / "home already exists"
warnings, which come with exit 0. On failure the step also prints who holds
that uid and gid on the secondary, because the likely causes are a **UID
already taken** there (the two bastions' user tables drift when accounts are
created in different orders) and a **stale group of the same name with a
different GID**, which makes `groupadd -g` fail and then `useradd -g` fail
against a GID that does not exist.

**Not to be confused with the restore feature.** Restore added nothing to the
create path: `7ccc181` left the secondary steps untouched, and the mirror is
byte-identical to before it was extracted into an asset (`bc47563`).

**Separately, the mirror step was taking the wrong timeout.** The worker picked
its 40s wait by matching `stat -c %u /efs/home`, but `143e690` had refactored
the step to `stat -c %u "$H"` — so the match silently stopped working and the
step took the 6s `STEP_WAIT` while its own retry loop runs up to ~24s. Nothing
fails loudly when that happens: the worker logs `TIMEOUT — prompt bump missed`
and sends the *next* step into a shell still running this one, where the TTY
hands those bytes to the running command instead of bash (the same mechanism as
"Multi-line paste" below). The matcher is now `SECONDARY_MIRROR_MARK` and
`secondary_mirror_step_matches_its_wait` pins the const and the script
together, since they live in different files and drifted apart once already.

When triaging: get the secondary tab's scrollback and the `[secondary i-…]`
lines from the app log. `secondary: useradd failed: …` names the cause outright;
`step N/M done in …ms (TIMEOUT — prompt bump missed)` means the drip-feed
desynced instead.

**Root cause, found 2026-08-11:** `useradd: UID 1011 is not unique`. The
primary allocated uid 1011 while 1011 belonged to a different person on the
secondary — someone had created that account on one bastion and not the other,
so the two boxes' counters had drifted. See "uid/gid allocation, and Bastion
User Sync" above for the fix on both sides: new accounts now take one number
free on both, and the existing drift is repaired by the sync dialog.

### Multi-line paste — only first command runs

Symptom: user pastes N commands from Notepad, all N lines appear echoed in the terminal, but `history` shows only the first (and occasionally 2–3 fast ones); subsequent lines never execute.

Root cause: the drip-feed in `paste_to_connection_tab` previously slept a fixed delay between lines. If the remote shell is still running the previous command when the next `\r` arrives, the TTY line discipline hands the queued bytes to that running command's stdin (where they're discarded) instead of letting bash read them as new commands. Echo happens at the kernel level regardless, so everything looks pasted.

Fix in place (commit on `brandons_changes`): `PtySession.prompt_ready: Arc<(Mutex<u64>, Condvar)>` — a counter that bumps each time the parser sees a fresh shell prompt at the cursor line (bare `$ `/`# ` from the custom PS1, or any `user@host…$/#`). The paste worker snapshots the counter, writes one line, and waits on the condvar (2.5s timeout fallback) before the next line. Prompt-detection lives next to the existing `cursor_is_user_host_prompt` check in the output-processing loop.

If this regresses: verify the PS1 still ends with `$ ` / `# ` (set by `PREP_TERMINAL_COMMAND`), and check the prompt-ready signal site fires by greping debug logs for prompt redraws right after pasted-line output.

### Terminal selection / copy-paste — intermittent

Symptoms (cluster together): highlight appears but right-click copy is empty (next paste returns previous clipboard content), AND double-click word selection silently produces nothing. Keyboard input still works.

Suspect helpers, all in `src/bin/ec2_manager_gui.rs`:
- `pixel_to_grid_cell` — depends on `sel_cell_w/h`, computed from `term_rect` ÷ grid dims. If grid dims are stale, mouse → cell mapping is off and extraction reads wrong row.
- `set_scrollback_for_top_abs_row[_checked]` — vt100 silently clamps if `top_abs_row` exceeds the 2500-line scrollback cap. The `_checked` variant returns `None` on clamp; `extract_selection_text` and the double-click path both use it.
- `find_word_bounds` — returns `(col, col)` on a non-word char, which the double-click handler now logs explicitly.
- `extract_selection_text` — returns `""` on clamp; right-click copy preserves the clipboard on empty extraction (intentional — avoids "right-click ate my clipboard"), which is why a failed copy looks like "paste returned previous content".

Hardening already in place: cell size is computed from `parser.screen().size()` (live grid), not `session.last_size` (which lags during resize).

Diagnostic logs already present — to repro & diagnose, ask the user to capture log lines from the affected tab and look for:
- `primary_pressed tab=… pos=… rect=… cell=…x… live=(RxC) last_size=… cell=(row,col) abs=… scroll_off=…` — TRACE level. Shows whether pointer→cell mapping is sane and whether `live` vs `last_size` disagree.
- `double-click tab=… cell=(row,col) abs_row=… screen_row=… actual_sb=… word=(start..end) row="…"` — DEBUG. The `row=` preview tells you whether the parser returned the row the user actually clicked on.
- `double-click tab=… abs_row=… clamped (past scrollback cap)` — WARN. Selection was past the 2500-line buffer.
- `right-click copy tab=… coords=(abs …) vr=… raw_len=…` — existing DEBUG line; `raw_len=0` means extraction came back empty.
- `extract_selection_text: start.abs_row=… clamped …` — eprintln, shows up on stderr.

When triaging next session, ask the user for the log block around the failed click and walk it top-down: live grid vs last_size → cell mapping → abs_row → screen_row → row preview → word bounds / raw_len.
