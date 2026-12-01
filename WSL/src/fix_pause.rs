//! Temporary pause switches for the unattended on-call watchers.
//!
//! Edit > Manage Fixes lists every watcher the user is armed for and lets
//! a person stop one for a while, to resolve an incident by hand without the
//! app acknowledging, terminating or escalating underneath them.
//!
//! * **Session only, never persisted.** A pause that survived a restart would
//!   leave pages unattended with nothing on screen saying so; every launch
//!   starts with everything running.
//! * **A paused watcher skips its whole poll** -- no new alerts, no timers
//!   advanced, no escalations. Deadlines are absolute, so on resume an
//!   incident already past its deadline acts on the first poll.
//! * Manual Run Remediation / Test Alert Match are not affected.

use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Fix {
    Reaper,
    Pingdom,
    UnhealthyHost,
    InstanceAge,
    Grafana,
    CustomAlerts,
    DiskGrow,
    NodeExporter,
}

impl Fix {
    pub fn label(self) -> &'static str {
        match self {
            Fix::Reaper => "Reaper Down",
            Fix::Pingdom => "Pingdom",
            Fix::UnhealthyHost => "Unhealthy Host",
            Fix::InstanceAge => "Instance Age",
            Fix::Grafana => "Grafana Missing-* Info",
            Fix::CustomAlerts => "Custom Alerts",
            Fix::DiskGrow => "Disk Utilization (EC2)",
            Fix::NodeExporter => "Node Exporter (EC2)",
        }
    }
}

/// How long a paused watcher sleeps between checks of its switch.
pub const PAUSED_RECHECK: Duration = Duration::from_secs(5);

#[derive(Default)]
struct State {
    paused: BTreeSet<Fix>,
}

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(State::default()))
}

fn lock() -> std::sync::MutexGuard<'static, State> {
    state().lock().unwrap_or_else(|p| p.into_inner())
}

pub fn is_paused(fix: Fix) -> bool {
    lock().paused.contains(&fix)
}

pub fn set_paused(fix: Fix, paused: bool) {
    let mut s = lock();
    if paused {
        s.paused.insert(fix);
    } else {
        s.paused.remove(&fix);
    }
}

/// Top-of-loop guard : when paused, sleeps `PAUSED_RECHECK` and returns true,
/// and the caller `continue`s.
pub fn hold(fix: Fix) -> bool {
    if is_paused(fix) {
        std::thread::sleep(PAUSED_RECHECK);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // One test: the state is process-wide and would race under the
    // parallel runner if split.
    #[test]
    fn fixes_run_by_default_and_pause_independently() {
        assert!(!is_paused(Fix::Reaper));
        set_paused(Fix::Reaper, true);
        assert!(is_paused(Fix::Reaper));
        assert!(!is_paused(Fix::Pingdom));
        set_paused(Fix::Reaper, false);
        assert!(!is_paused(Fix::Reaper));
        assert!(!hold(Fix::Reaper));
    }

    #[test]
    fn fix_pause_lists_disk_grow() {
        assert_eq!(Fix::DiskGrow.label(), "Disk Utilization (EC2)");
        // Not paused by default, and pausing it touches no other watcher.
        // Uses DiskGrow only, so it cannot race the Reaper test above.
        assert!(!is_paused(Fix::DiskGrow));
        set_paused(Fix::DiskGrow, true);
        assert!(is_paused(Fix::DiskGrow));
        assert!(!is_paused(Fix::Grafana));
        set_paused(Fix::DiskGrow, false);
        assert!(!is_paused(Fix::DiskGrow));
    }
}

#[cfg(test)]
mod node_exporter_tests {
    use super::*;

    #[test]
    fn fix_pause_lists_node_exporter() {
        assert_eq!(Fix::NodeExporter.label(), "Node Exporter (EC2)");
        // Uses NodeExporter only, so it cannot race the tests above.
        assert!(!is_paused(Fix::NodeExporter));
        set_paused(Fix::NodeExporter, true);
        assert!(is_paused(Fix::NodeExporter));
        assert!(!is_paused(Fix::InstanceAge));
        set_paused(Fix::NodeExporter, false);
        assert!(!is_paused(Fix::NodeExporter));
    }
}
