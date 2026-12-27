//! Notices a change of network when no host app is there to report it (the command line),
//! by asking for the network id every so often.

use std::time::{Duration, SystemTime};

use crate::netid::NetworkId;

const POLL: Duration = Duration::from_secs(1);
/// Reads in a row that have to agree before a change counts.
const SETTLE: u32 = 2;
/// A poll that comes back this late means the machine slept in between.
const SLEPT: Duration = Duration::from_secs(10);

/// The wall clock is used because the monotonic one can stand still during suspend.
/// A clock set back is not a resume.
fn resumed(before: SystemTime, after: SystemTime) -> bool {
    after.duration_since(before).is_ok_and(|gap| gap >= SLEPT)
}

struct Debounce {
    current: Option<NetworkId>,
    candidate: Option<NetworkId>,
    seen: u32,
}

impl Debounce {
    fn new(current: Option<NetworkId>) -> Self {
        Self {
            current,
            candidate: None,
            seen: 0,
        }
    }

    /// True once when a different network has settled. Being offline (None) is not a
    /// change, so dropping and coming back to the same network says nothing.
    fn changed(&mut self, now: Option<NetworkId>) -> bool {
        let Some(now) = now.filter(|n| self.current.as_ref() != Some(n)) else {
            self.candidate = None;
            return false;
        };
        if self.candidate.as_ref() == Some(&now) {
            self.seen += 1;
        } else {
            self.candidate = Some(now);
            self.seen = 1;
        }
        if self.seen < SETTLE {
            return false;
        }
        self.current = self.candidate.take();
        true
    }
}

pub(crate) fn spawn() -> tokio::task::AbortHandle {
    tokio::spawn(async {
        let mut state = Debounce::new(crate::netid::current());
        let mut last = SystemTime::now();
        loop {
            tokio::time::sleep(POLL).await;
            let now = SystemTime::now();
            let woke = resumed(last, now);
            last = now;
            if state.changed(crate::netid::current()) || woke {
                log::info!("[*] network changed or system resumed, re-checking the tunnel");
                crate::context::notify_cli_network_changed();
            }
        }
    })
    .abort_handle()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(name: &str) -> Option<NetworkId> {
        Some(NetworkId::Named(name.into()))
    }

    #[test]
    fn a_change_counts_once_it_has_settled() {
        let mut state = Debounce::new(net("a"));
        assert!(!state.changed(net("b")));
        assert!(state.changed(net("b")));
        assert!(!state.changed(net("b")));
    }

    #[test]
    fn only_a_long_gap_forwards_is_a_resume() {
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        assert!(!resumed(start, start + POLL));
        assert!(resumed(start, start + SLEPT));
        assert!(!resumed(start, start - SLEPT));
    }

    #[test]
    fn flapping_and_going_offline_are_ignored() {
        let mut state = Debounce::new(net("a"));
        assert!(!state.changed(net("b")));
        assert!(!state.changed(net("a")));
        assert!(!state.changed(net("b")));
        assert!(!state.changed(None));
        assert!(!state.changed(net("b")));
        assert!(!state.changed(None));
        assert!(!state.changed(net("a")));
    }
}
