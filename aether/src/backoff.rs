//! Longer, randomised waits after scans that keep finding nothing, so a blocked network
//! is not scanned every couple of seconds at the cost of mobile data, and many clients
//! do not retry in step.

use std::time::Duration;

use rand::RngExt;

const CEILING: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
pub(crate) struct Backoff {
    misses: u32,
}

impl Backoff {
    /// The wait after one more miss: `base`, doubled for each miss before it, up to a
    /// minute (or `base` if that is longer), then moved by up to a quarter either way.
    pub(crate) fn next(&mut self, base: Duration) -> Duration {
        let grown = base
            .saturating_mul(1 << self.misses.min(8))
            .min(CEILING.max(base));
        self.misses = self.misses.saturating_add(1);
        let millis = grown.as_millis() as u64;
        Duration::from_millis(rand::rng().random_range(millis - millis / 4..=millis + millis / 4))
    }

    /// The depth to scan at. `smart` starts quick and goes deeper after each miss, so
    /// data is spent only where the quick scan is not enough. Other modes stay as asked.
    pub(crate) fn scan_mode<'a>(&self, asked: &'a str) -> &'a str {
        if asked != "smart" {
            return asked;
        }
        match self.misses {
            0 => "turbo",
            1 => "balanced",
            _ => "thorough",
        }
    }

    pub(crate) fn reset(&mut self) {
        self.misses = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn within(delay: Duration, secs: u64) -> bool {
        let millis = delay.as_millis() as u64;
        (secs * 750..=secs * 1250).contains(&millis)
    }

    #[test]
    fn waits_double_up_to_the_ceiling_and_start_over() {
        let base = Duration::from_secs(2);
        let mut backoff = Backoff::default();
        for secs in [2, 4, 8, 16, 32, 60, 60] {
            assert!(within(backoff.next(base), secs));
        }
        backoff.reset();
        assert!(within(backoff.next(base), 2));
    }

    #[test]
    fn smart_goes_deeper_after_each_miss() {
        let mut backoff = Backoff::default();
        for mode in ["turbo", "balanced", "thorough", "thorough"] {
            assert_eq!(backoff.scan_mode("smart"), mode);
            assert_eq!(backoff.scan_mode("stealth"), "stealth");
            backoff.next(Duration::from_secs(2));
        }
        backoff.reset();
        assert_eq!(backoff.scan_mode("smart"), "turbo");
    }

    #[test]
    fn a_long_base_is_not_shortened() {
        let mut backoff = Backoff::default();
        assert!(within(backoff.next(Duration::from_secs(300)), 300));
        assert!(within(backoff.next(Duration::from_secs(300)), 300));
    }
}
