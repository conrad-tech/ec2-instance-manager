//! "Is the prep terminal finished?" as an observable fact.
//!
//! The prep sequence is about ten shell commands sent in one burst, each of
//! which redraws a prompt, so "a prompt appeared" says nothing about whether
//! it is done. The prep is therefore followed by one more command that prints
//! a unique marker; the output loop feeds every chunk of terminal output to
//! `feed`, and anyone who needs the shell quiet calls `wait_idle`.
//!
//! The marker is assembled by the remote shell (`printf` with a `%s`), so the
//! typed command line, which the shell echoes back, never contains the
//! finished marker and cannot complete the gate by itself.

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct State {
    /// The assembled marker we are waiting for, while a prep is in flight.
    pending: Option<String>,
    /// The tail of recent output, so a marker split across two chunks is found.
    scan: Vec<u8>,
    /// Makes every nonce different, even within one clock tick.
    arms: u64,
}

#[derive(Default)]
pub struct PrepGate {
    state: Mutex<State>,
    cv: Condvar,
}

impl PrepGate {
    /// Starts waiting for a prep. Returns the nonce to put in
    /// `marker_command`. Replaces any earlier wait: its marker is ignored.
    pub fn arm(&self) -> String {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.arms += 1;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        let nonce = format!("{nanos:x}{:x}", s.arms);
        s.pending = Some(assembled(&nonce));
        s.scan.clear();
        nonce
    }

    /// The command that follows the prep. Its output carries the marker
    /// inside a terminal-title escape (nothing is drawn), then `clear` wipes
    /// the echoed command line.
    pub fn marker_command(nonce: &str) -> Vec<u8> {
        format!("printf '\\033]0;__PREP_OK_%s__\\007' '{nonce}'; clear\r").into_bytes()
    }

    /// Offers a chunk of terminal output. True when it completed the marker.
    pub fn feed(&self, bytes: &[u8]) -> bool {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(marker) = s.pending.clone() else {
            return false;
        };
        s.scan.extend_from_slice(bytes);
        let m = marker.as_bytes();
        if s.scan.windows(m.len()).any(|w| w == m) {
            s.pending = None;
            s.scan.clear();
            self.cv.notify_all();
            return true;
        }
        let keep = m.len().saturating_sub(1);
        if s.scan.len() > keep * 2 + 64 {
            let cut = s.scan.len() - keep;
            s.scan.drain(..cut);
        }
        false
    }

    /// True while a prep has been armed and its marker has not arrived.
    pub fn in_flight(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).pending.is_some()
    }

    /// The marker an armed prep is waiting for (what the remote shell will
    /// print). For diagnostics and for the tests' simulated shell.
    pub fn pending_marker(&self) -> Option<String> {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).pending.clone()
    }

    /// Stops waiting (the marker never came). Wakes any waiter.
    pub fn give_up(&self) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.pending = None;
        s.scan.clear();
        self.cv.notify_all();
    }

    /// Blocks until no prep is in flight. True when idle, false on timeout.
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while s.pending.is_some() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            s = match self.cv.wait_timeout(s, left) {
                Ok((g, _)) => g,
                Err(e) => e.into_inner().0,
            };
        }
        true
    }
}

fn assembled(nonce: &str) -> String {
    format!("__PREP_OK_{nonce}__")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn output_for(nonce: &str) -> Vec<u8> {
        format!("\x1b]0;{}\x07", assembled(nonce)).into_bytes()
    }

    #[test]
    fn arming_marks_a_prep_in_flight_and_nothing_else_does() {
        let g = PrepGate::default();
        assert!(!g.in_flight());
        assert!(!g.feed(b"anything"), "feeding while idle is a no-op");
        let _ = g.arm();
        assert!(g.in_flight());
    }

    #[test]
    fn the_echoed_command_line_does_not_complete_the_gate() {
        // The shell echoes what was typed. That text must not look finished.
        let g = PrepGate::default();
        let nonce = g.arm();
        assert!(!g.feed(&PrepGate::marker_command(&nonce)));
        assert!(g.in_flight());
    }

    #[test]
    fn the_marker_the_shell_prints_completes_it() {
        let g = PrepGate::default();
        let nonce = g.arm();
        assert!(g.feed(&output_for(&nonce)));
        assert!(!g.in_flight());
    }

    #[test]
    fn a_marker_split_across_two_chunks_still_completes_it() {
        let g = PrepGate::default();
        let nonce = g.arm();
        let out = output_for(&nonce);
        let (a, b) = out.split_at(out.len() / 2);
        assert!(!g.feed(a));
        assert!(g.feed(b));
    }

    #[test]
    fn ordinary_output_never_completes_it() {
        let g = PrepGate::default();
        g.arm();
        for _ in 0..50 {
            assert!(!g.feed(b"drwxr-xr-x 2 root root 4096 Jan  1 00:00 __PREP_OK_ not it\r\n"));
        }
        assert!(g.in_flight());
    }

    #[test]
    fn an_earlier_preps_marker_does_not_complete_a_newer_one() {
        let g = PrepGate::default();
        let old = g.arm();
        let new = g.arm();
        assert_ne!(old, new);
        assert!(!g.feed(&output_for(&old)));
        assert!(g.in_flight());
        assert!(g.feed(&output_for(&new)));
    }

    #[test]
    fn wait_idle_returns_at_once_when_nothing_is_armed() {
        let g = PrepGate::default();
        let t = Instant::now();
        assert!(g.wait_idle(Duration::from_secs(5)));
        assert!(t.elapsed() < Duration::from_millis(200));
    }

    #[test]
    fn wait_idle_times_out_when_the_marker_never_comes_and_give_up_clears_it() {
        let g = PrepGate::default();
        g.arm();
        assert!(!g.wait_idle(Duration::from_millis(80)));
        g.give_up();
        assert!(g.wait_idle(Duration::from_millis(80)));
    }

    #[test]
    fn wait_idle_wakes_when_the_marker_arrives() {
        let g = Arc::new(PrepGate::default());
        let nonce = g.arm();
        let g2 = g.clone();
        let feeder = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            g2.feed(&output_for(&nonce));
        });
        let t = Instant::now();
        assert!(g.wait_idle(Duration::from_secs(5)));
        assert!(t.elapsed() >= Duration::from_millis(90), "it must actually wait");
        feeder.join().unwrap();
    }

    #[test]
    fn the_marker_command_prints_nothing_visible_and_clears_the_screen() {
        let c = String::from_utf8(PrepGate::marker_command("abc123")).unwrap();
        assert!(c.ends_with("clear\r"));
        assert!(c.contains("]0;"), "carried in a title escape, not drawn");
        assert!(c.is_ascii());
    }
}
