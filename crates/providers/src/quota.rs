use std::sync::Mutex;

use serde::Serialize;
use ynh_domain::time::{now_ts, quota_day};

use crate::ProviderError;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct QuotaStatus {
    pub day: String,
    pub used_units: u64,
    pub daily_limit: u64,
    pub remaining_units: u64,
    pub exhausted: bool,
    pub search: Option<SearchQuota>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SearchQuota {
    pub used_calls: u64,
    pub daily_limit: u64,
    pub exhausted: bool,
}

/// Locally tracked estimate of quota usage. The provider is the source of truth:
/// a `quotaExceeded` response marks the day as exhausted regardless of the estimate.
#[derive(Debug)]
pub struct QuotaTracker {
    inner: Mutex<Inner>,
}

#[derive(Debug)]
struct Inner {
    day: String,
    used: u64,
    limit: u64,
    exhausted: bool,
}

impl QuotaTracker {
    pub fn new(daily_limit: u64, used_today: u64) -> Self {
        QuotaTracker {
            inner: Mutex::new(Inner {
                day: quota_day(now_ts()),
                used: used_today,
                limit: daily_limit,
                exhausted: false,
            }),
        }
    }

    fn roll(inner: &mut Inner) {
        let today = quota_day(now_ts());
        if inner.day != today {
            inner.day = today;
            inner.used = 0;
            inner.exhausted = false;
        }
    }

    /// Reserves `cost` units or fails with `QuotaExhausted` without spending.
    pub fn reserve(&self, cost: u32) -> Result<(), ProviderError> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self::roll(&mut inner);
        if inner.exhausted || inner.used + u64::from(cost) > inner.limit {
            return Err(ProviderError::QuotaExhausted);
        }
        inner.used += u64::from(cost);
        Ok(())
    }

    pub fn mark_exhausted(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self::roll(&mut inner);
        inner.exhausted = true;
    }

    /// Replaces today's usage (e.g. after switching provider, whose usage is
    /// tracked separately) and clears a sticky exhaustion flag.
    pub fn reset(&self, used_today: u64) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.day = quota_day(now_ts());
        inner.used = used_today;
        inner.exhausted = false;
    }

    pub fn set_limit(&self, limit: u64) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.limit = limit;
    }

    pub fn status(&self) -> QuotaStatus {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self::roll(&mut inner);
        QuotaStatus {
            day: inner.day.clone(),
            used_units: inner.used,
            daily_limit: inner.limit,
            remaining_units: inner.limit.saturating_sub(inner.used),
            exhausted: inner.exhausted || inner.used >= inner.limit,
            search: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserves_until_exhausted() {
        let q = QuotaTracker::new(250, 0);
        q.reserve(100).unwrap();
        q.reserve(100).unwrap();
        assert_eq!(q.reserve(100), Err(ProviderError::QuotaExhausted));
        q.reserve(50).unwrap();
        assert!(q.status().exhausted);
        let q = QuotaTracker::new(1000, 0);
        q.mark_exhausted();
        assert_eq!(q.reserve(1), Err(ProviderError::QuotaExhausted));
        q.reset(400);
        assert_eq!(q.status().used_units, 400);
        q.reserve(1).unwrap();
    }
}
