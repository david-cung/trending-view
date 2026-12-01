use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Minimal circuit breaker: opens after `threshold` consecutive failures and
/// allows a single trial request after `cooldown` (half-open).
#[derive(Debug)]
pub struct CircuitBreaker {
    threshold: u32,
    cooldown: Duration,
    state: Mutex<State>,
}

#[derive(Debug)]
struct State {
    consecutive_failures: u32,
    open_until: Option<Instant>,
    trial_in_flight: bool,
}

impl CircuitBreaker {
    pub fn new(threshold: u32, cooldown: Duration) -> Self {
        CircuitBreaker {
            threshold: threshold.max(1),
            cooldown,
            state: Mutex::new(State {
                consecutive_failures: 0,
                open_until: None,
                trial_in_flight: false,
            }),
        }
    }

    /// Returns false if the request must be rejected without calling the provider.
    pub fn allow(&self) -> bool {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match s.open_until {
            None => true,
            Some(until) if Instant::now() < until => false,
            Some(_) => {
                if s.trial_in_flight {
                    false
                } else {
                    s.trial_in_flight = true;
                    true
                }
            }
        }
    }

    pub fn record_success(&self) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.consecutive_failures = 0;
        s.open_until = None;
        s.trial_in_flight = false;
    }

    pub fn record_failure(&self) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.consecutive_failures = s.consecutive_failures.saturating_add(1);
        s.trial_in_flight = false;
        if s.consecutive_failures >= self.threshold {
            s.open_until = Some(Instant::now() + self.cooldown);
        }
    }

    /// Releases a half-open trial slot for a request whose outcome says nothing
    /// about provider health (e.g. a 404).
    pub fn record_neutral(&self) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.trial_in_flight {
            s.trial_in_flight = false;
            s.consecutive_failures = 0;
            s.open_until = None;
        }
    }

    pub fn is_open(&self) -> bool {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.open_until.is_some_and(|u| Instant::now() < u)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_and_half_opens() {
        let cb = CircuitBreaker::new(2, Duration::from_millis(20));
        assert!(cb.allow());
        cb.record_failure();
        assert!(cb.allow());
        cb.record_failure();
        assert!(!cb.allow());
        assert!(cb.is_open());
        std::thread::sleep(Duration::from_millis(30));
        assert!(cb.allow(), "trial request allowed after cooldown");
        assert!(!cb.allow(), "only one trial at a time");
        cb.record_success();
        assert!(cb.allow());
        assert!(!cb.is_open());
    }
}
