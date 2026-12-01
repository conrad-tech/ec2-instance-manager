//! Session-only state for minimized dialogs. See
//! `docs/superpowers/specs/2026-11-30-dialog-minimize-design.md`.

/// What a minimized dialog's chip says about its run.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockStatus {
    Idle,
    Running,
    Good,
    Bad,
}

#[derive(Clone, Debug)]
pub struct DockEntry {
    pub key: String,
    pub title: String,
    pub minimized: bool,
    pub status: DockStatus,
    /// One line of result, shown on the chip's hover text.
    pub detail: String,
}

impl DockEntry {
    /// ASCII only, and different per status, so colour is never the sole signal.
    pub fn chip_label(&self) -> String {
        let mark = match self.status {
            DockStatus::Idle => "[-]",
            DockStatus::Running => "[...]",
            DockStatus::Good => "[ok]",
            DockStatus::Bad => "[!]",
        };
        format!("{mark} {}", short_title(&self.title))
    }
}

/// Drops the "Scripts - " prefix; chips are small.
pub fn short_title(title: &str) -> String {
    for prefix in ["Scripts \u{2014} ", "Scripts - "] {
        if let Some(rest) = title.strip_prefix(prefix) {
            return rest.to_string();
        }
    }
    title.to_string()
}

struct Slot {
    entry: DockEntry,
    seen: bool,
}

/// Every dialog that has been drawn through `begin` this session.
///
/// An entry lives only while its dialog keeps calling `begin` each frame, so
/// a dialog whose gate closed (or whose state was dropped) loses its chip
/// even while minimized: the dialog's own gate re-check stays authoritative.
#[derive(Default)]
pub struct DockedDialogs {
    slots: Vec<Slot>,
}

impl DockedDialogs {
    pub fn begin_frame(&mut self) {
        for s in &mut self.slots {
            s.seen = false;
        }
    }

    /// Registers the dialog and marks it seen. True means draw it.
    pub fn begin(&mut self, key: &str, title: &str) -> bool {
        if let Some(s) = self.slots.iter_mut().find(|s| s.entry.key == key) {
            s.seen = true;
            s.entry.title = title.to_string();
            return !s.entry.minimized;
        }
        self.slots.push(Slot {
            entry: DockEntry {
                key: key.to_string(),
                title: title.to_string(),
                minimized: false,
                status: DockStatus::Idle,
                detail: String::new(),
            },
            seen: true,
        });
        true
    }

    pub fn end_frame(&mut self) {
        self.slots.retain(|s| s.seen);
    }

    fn slot(&mut self, key: &str) -> Option<&mut DockEntry> {
        self.slots.iter_mut().find(|s| s.entry.key == key).map(|s| &mut s.entry)
    }

    pub fn minimize(&mut self, key: &str) {
        if let Some(e) = self.slot(key) {
            e.minimized = true;
        }
    }

    /// Clears a finished flash; a run still in progress stays `Running`.
    pub fn restore(&mut self, key: &str) {
        if let Some(e) = self.slot(key) {
            e.minimized = false;
            if matches!(e.status, DockStatus::Good | DockStatus::Bad) {
                e.status = DockStatus::Idle;
                e.detail.clear();
            }
        }
    }

    pub fn set_running(&mut self, key: &str) {
        if let Some(e) = self.slot(key) {
            e.status = DockStatus::Running;
            e.detail.clear();
        }
    }

    /// Drops a `Running` mark when no run actually started (a refused start,
    /// a forgotten job). Leaves Good and Bad alone.
    pub fn clear_running(&mut self, key: &str) {
        if let Some(e) = self.slot(key) {
            if e.status == DockStatus::Running {
                e.status = DockStatus::Idle;
            }
        }
    }

    /// Records a finished run. Only a minimized dialog flashes: an open one
    /// already shows its result, and an unknown key (closed dialog) is a no-op.
    pub fn report(&mut self, key: &str, status: DockStatus, detail: &str) {
        debug_assert!(matches!(status, DockStatus::Good | DockStatus::Bad));
        if let Some(e) = self.slot(key) {
            if e.minimized {
                // A failure stays until the dialog is restored: a failed
                // upgrade is followed by a successful re-check, and the chip
                // must not turn green over it.
                if e.status != DockStatus::Bad {
                    e.status = status;
                    e.detail = detail.to_string();
                }
            } else if e.status == DockStatus::Running {
                e.status = DockStatus::Idle;
            }
        }
    }

    pub fn minimized(&self) -> Vec<&DockEntry> {
        self.slots.iter().filter(|s| s.entry.minimized).map(|s| &s.entry).collect()
    }

    pub fn is_minimized(&self, key: &str) -> bool {
        self.slots.iter().any(|s| s.entry.key == key && s.entry.minimized)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(d: &mut DockedDialogs, keys: &[(&str, &str)]) {
        d.begin_frame();
        for (k, t) in keys {
            d.begin(k, t);
        }
        d.end_frame();
    }

    #[test]
    fn begin_registers_and_returns_true_until_minimized() {
        let mut d = DockedDialogs::default();
        assert!(d.begin("a", "A"));
        d.minimize("a");
        assert!(!d.begin("a", "A"));
    }

    #[test]
    fn a_minimized_entry_not_begun_in_a_frame_is_swept() {
        let mut d = DockedDialogs::default();
        d.begin("a", "A");
        d.minimize("a");
        d.begin_frame();
        d.end_frame();
        assert!(!d.is_minimized("a"));
        assert!(d.minimized().is_empty());
    }

    #[test]
    fn a_minimized_entry_begun_every_frame_survives() {
        let mut d = DockedDialogs::default();
        d.begin("a", "A");
        d.minimize("a");
        frame(&mut d, &[("a", "A")]);
        frame(&mut d, &[("a", "A")]);
        assert!(d.is_minimized("a"));
    }

    #[test]
    fn report_on_a_minimized_entry_sets_good_or_bad_with_detail() {
        let mut d = DockedDialogs::default();
        d.begin("a", "A");
        d.minimize("a");
        d.report("a", DockStatus::Good, "all healthy");
        let e = d.minimized()[0];
        assert_eq!(e.status, DockStatus::Good);
        assert_eq!(e.detail, "all healthy");
        d.report("a", DockStatus::Bad, "node down");
        assert_eq!(d.minimized()[0].status, DockStatus::Bad);
    }

    #[test]
    fn report_on_an_unminimized_entry_is_ignored_and_status_stays_idle() {
        let mut d = DockedDialogs::default();
        d.begin("a", "A");
        d.report("a", DockStatus::Good, "x");
        d.minimize("a");
        assert_eq!(d.minimized()[0].status, DockStatus::Idle);
    }

    #[test]
    fn report_for_an_unknown_key_creates_nothing() {
        let mut d = DockedDialogs::default();
        d.report("ghost", DockStatus::Bad, "x");
        d.set_running("ghost");
        assert!(d.minimized().is_empty());
        assert!(!d.begin("ghost", "G") || !d.is_minimized("ghost"));
    }

    #[test]
    fn restore_clears_good_and_bad_but_not_running() {
        let mut d = DockedDialogs::default();
        d.begin("a", "A");
        d.minimize("a");
        d.report("a", DockStatus::Good, "ok");
        d.restore("a");
        d.minimize("a");
        assert_eq!(d.minimized()[0].status, DockStatus::Idle);

        d.set_running("a");
        d.restore("a");
        d.minimize("a");
        assert_eq!(d.minimized()[0].status, DockStatus::Running);
    }

    #[test]
    fn set_running_then_report_good_ends_good() {
        let mut d = DockedDialogs::default();
        d.begin("a", "A");
        d.set_running("a");
        d.minimize("a");
        assert_eq!(d.minimized()[0].status, DockStatus::Running);
        d.report("a", DockStatus::Good, "done");
        assert_eq!(d.minimized()[0].status, DockStatus::Good);
    }

    #[test]
    fn two_keys_with_one_title_are_independent() {
        let mut d = DockedDialogs::default();
        d.begin("x1", "Open in VS Code");
        d.begin("x2", "Open in VS Code");
        d.minimize("x1");
        d.minimize("x2");
        d.report("x1", DockStatus::Bad, "boom");
        let m = d.minimized();
        assert_eq!(m[0].status, DockStatus::Bad);
        assert_eq!(m[1].status, DockStatus::Idle);
    }

    #[test]
    fn chip_label_differs_per_status() {
        let mut e = DockEntry {
            key: "j".into(),
            title: "Jira Tickets".into(),
            minimized: true,
            status: DockStatus::Idle,
            detail: String::new(),
        };
        assert_eq!(e.chip_label(), "[-] Jira Tickets");
        e.status = DockStatus::Running;
        assert_eq!(e.chip_label(), "[...] Jira Tickets");
        e.status = DockStatus::Good;
        assert_eq!(e.chip_label(), "[ok] Jira Tickets");
        e.status = DockStatus::Bad;
        assert_eq!(e.chip_label(), "[!] Jira Tickets");
    }

    #[test]
    fn short_title_drops_the_scripts_prefix() {
        assert_eq!(short_title("Scripts \u{2014} Vault Health Check"), "Vault Health Check");
        assert_eq!(short_title("Scripts - Cassandra Cert"), "Cassandra Cert");
        assert_eq!(short_title("Jira Tickets"), "Jira Tickets");
    }

    #[test]
    fn minimized_keeps_registration_order() {
        let mut d = DockedDialogs::default();
        d.begin("b", "B");
        d.begin("a", "A");
        d.minimize("a");
        d.minimize("b");
        let keys: Vec<_> = d.minimized().iter().map(|e| e.key.as_str()).collect();
        assert_eq!(keys, ["b", "a"]);
    }

    #[test]
    fn a_bad_result_is_not_overwritten_by_a_later_good_one() {
        // A failed disk upgrade is followed by a successful re-check; the
        // chip must still say the upgrade failed.
        let mut d = DockedDialogs::default();
        d.begin("a", "A");
        d.minimize("a");
        d.report("a", DockStatus::Bad, "upgrade failed");
        d.report("a", DockStatus::Good, "Check finished");
        let e = d.minimized()[0];
        assert_eq!(e.status, DockStatus::Bad);
        assert_eq!(e.detail, "upgrade failed");
        d.restore("a");
        d.minimize("a");
        d.report("a", DockStatus::Good, "ok");
        assert_eq!(d.minimized()[0].status, DockStatus::Good);
    }

    #[test]
    fn clear_running_returns_a_stuck_chip_to_idle_and_touches_nothing_else() {
        let mut d = DockedDialogs::default();
        d.begin("a", "A");
        d.minimize("a");
        d.set_running("a");
        d.clear_running("a");
        assert_eq!(d.minimized()[0].status, DockStatus::Idle);
        d.report("a", DockStatus::Bad, "x");
        d.clear_running("a");
        assert_eq!(d.minimized()[0].status, DockStatus::Bad);
        d.clear_running("ghost");
    }
}
