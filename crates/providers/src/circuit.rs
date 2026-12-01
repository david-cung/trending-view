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

/// Admission for one request. Exactly one outcome is recorded; dropping the
/// attempt without an outcome (the request future was cancelled, or a local
/// check failed before sending) releases a half-open trial slot so the breaker
/// cannot stay closed to every caller forever.
#[must_use]
pub struct Attempt<'a> {
    breaker: &'a CircuitBreaker,
    trial: bool,
    resolved: bool,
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

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Returns `None` if the request must be rejected without calling the provider.
    pub fn try_acquire(&self) -> Option<Attempt<'_>> {
        let mut s = self.state();
        let trial = match s.open_until {
            None => false,
            Some(until) if Instant::now() < until => return None,
            Some(_) if s.trial_in_flight => return None,
            Some(_) => {
                s.trial_in_flight = true;
                true
            }
        };
        Some(Attempt {
            breaker: self,
            trial,
            resolved: false,
        })
    }
}

impl Attempt<'_> {
    pub fn success(mut self) {
        self.resolved = true;
        let mut s = self.breaker.state();
        s.consecutive_failures = 0;
        s.open_until = None;
        s.trial_in_flight = false;
    }

    pub fn failure(mut self) {
        self.resolved = true;
        let mut s = self.breaker.state();
        s.consecutive_failures = s.consecutive_failures.saturating_add(1);
        s.trial_in_flight = false;
        if s.consecutive_failures >= self.breaker.threshold {
            s.open_until = Some(Instant::now() + self.breaker.cooldown);
        }
    }

    /// The provider answered, but the outcome says nothing about its health
    /// (e.g. a 404). A trial that gets an answer closes the circuit.
    pub fn neutral(mut self) {
        self.resolved = true;
        if self.trial {
            let mut s = self.breaker.state();
            s.trial_in_flight = false;
            s.consecutive_failures = 0;
            s.open_until = None;
        }
    }
}

impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        if !self.resolved && self.trial {
            self.breaker.state().trial_in_flight = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_and_half_opens() {
        let cb = CircuitBreaker::new(2, Duration::from_millis(20));
        cb.try_acquire().unwrap().failure();
        cb.try_acquire().unwrap().failure();
        assert!(cb.try_acquire().is_none());
        std::thread::sleep(Duration::from_millis(30));
        let trial = cb
            .try_acquire()
            .expect("trial request allowed after cooldown");
        assert!(cb.try_acquire().is_none(), "only one trial at a time");
        trial.success();
        assert!(cb.try_acquire().is_some());
    }

    #[test]
    fn abandoned_trial_releases_the_slot() {
        let cb = CircuitBreaker::new(1, Duration::from_millis(10));
        cb.try_acquire().unwrap().failure();
        std::thread::sleep(Duration::from_millis(20));
        drop(cb.try_acquire().expect("trial"));
        let retry = cb
            .try_acquire()
            .expect("a cancelled trial must not wedge the breaker");
        retry.failure();
        assert!(
            cb.try_acquire().is_none(),
            "failed trial reopens the circuit"
        );
    }
}
