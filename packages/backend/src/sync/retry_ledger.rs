//! Per-provider retry bookkeeping for blob fetches.
//!
//! A provider that keeps failing is parked after a configured number of
//! consecutive failures and skipped for a cooldown that doubles up to
//! [`PARK_MAX`]. The ledger holds at most [`MAX_TRACKED_PEERS`] entries: at the
//! cap the entry with the oldest failure is dropped, so a node facing more
//! unreachable providers than the cap keeps a bounded amount of retry state
//! instead of one record per peer it has ever failed to reach.
//!
//! Spec: specs/sync-reconciliation.md § "Multi-Source Download" (SYNC-009)

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Maximum number of providers the ledger keeps retry state for.
///
/// The C5 configuration bounds a node at 50 unreachable peers; the cap leaves
/// headroom for a live provider set on top of that.
pub const MAX_TRACKED_PEERS: usize = 64;

/// Cooldown of the first park; doubles on every further park.
pub const PARK_INITIAL: Duration = Duration::from_secs(30);

/// Upper bound of the park cooldown.
pub const PARK_MAX: Duration = Duration::from_secs(600);

/// Consecutive failures after which a provider is parked by default.
pub const DEFAULT_FAILURE_THRESHOLD: u32 = 3;

#[derive(Debug, Clone)]
struct PeerRetryState {
    consecutive_failures: u32,
    /// `Some` while the provider is parked; the instant it becomes eligible again.
    parked_until: Option<Instant>,
    /// Cooldown applied by the next park, doubled after every park.
    park_duration: Duration,
    last_failure: Instant,
}

/// Consecutive-failure ledger with a hard cap on tracked providers.
#[derive(Debug, Clone)]
pub struct PeerRetryLedger {
    inner: Arc<Mutex<HashMap<String, PeerRetryState>>>,
    failure_threshold: u32,
}

impl PeerRetryLedger {
    pub fn new(failure_threshold: u32) -> Self {
        Self {
            inner: Arc::new(Mutex::new(HashMap::new())),
            failure_threshold: failure_threshold.max(1),
        }
    }

    /// Consecutive failures that park a provider.
    pub fn failure_threshold(&self) -> u32 {
        self.failure_threshold
    }

    /// Whether `provider` is parked right now. An expired park is cleared and
    /// the provider becomes eligible again with its failure count intact, so a
    /// provider that fails again is parked for longer next time.
    pub fn is_parked(&self, provider: &str) -> bool {
        self.is_parked_at(provider, Instant::now())
    }

    fn is_parked_at(&self, provider: &str, now: Instant) -> bool {
        let mut inner = self.inner.lock().expect("retry ledger poisoned");
        let Some(state) = inner.get_mut(provider) else {
            return false;
        };
        match state.parked_until {
            Some(until) if until > now => true,
            Some(_) => {
                state.parked_until = None;
                false
            }
            None => false,
        }
    }

    /// Record a failed attempt. Reaching the threshold parks the provider.
    pub fn record_failure(&self, provider: &str) {
        self.record_failure_at(provider, Instant::now());
    }

    fn record_failure_at(&self, provider: &str, now: Instant) {
        let mut inner = self.inner.lock().expect("retry ledger poisoned");
        if !inner.contains_key(provider) && inner.len() >= MAX_TRACKED_PEERS {
            evict_oldest(&mut inner);
        }
        let state = inner
            .entry(provider.to_owned())
            .or_insert_with(|| PeerRetryState {
                consecutive_failures: 0,
                parked_until: None,
                park_duration: PARK_INITIAL,
                last_failure: now,
            });
        state.consecutive_failures = state.consecutive_failures.saturating_add(1);
        state.last_failure = now;
        if state.consecutive_failures >= self.failure_threshold {
            state.parked_until = Some(now + state.park_duration);
            state.park_duration = (state.park_duration * 2).min(PARK_MAX);
        }
    }

    /// Record a successful attempt: the provider's state is dropped entirely.
    pub fn record_success(&self, provider: &str) {
        let mut inner = self.inner.lock().expect("retry ledger poisoned");
        inner.remove(provider);
    }

    /// Number of providers the ledger holds state for.
    pub fn tracked(&self) -> usize {
        self.inner.lock().expect("retry ledger poisoned").len()
    }

    /// Number of providers currently parked.
    pub fn parked(&self) -> usize {
        let now = Instant::now();
        self.inner
            .lock()
            .expect("retry ledger poisoned")
            .values()
            .filter(|state| state.parked_until.is_some_and(|until| until > now))
            .count()
    }
}

impl Default for PeerRetryLedger {
    fn default() -> Self {
        Self::new(DEFAULT_FAILURE_THRESHOLD)
    }
}

/// Drop the provider whose last failure is oldest; the cap is a bound, not a
/// statement about which provider matters.
fn evict_oldest(inner: &mut HashMap<String, PeerRetryState>) {
    let oldest = inner
        .iter()
        .min_by_key(|(_, state)| state.last_failure)
        .map(|(provider, _)| provider.clone());
    if let Some(provider) = oldest {
        inner.remove(&provider);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ledger(threshold: u32) -> PeerRetryLedger {
        PeerRetryLedger::new(threshold)
    }

    #[test]
    fn a_provider_is_parked_after_the_threshold() {
        let ledger = ledger(3);
        let now = Instant::now();

        for _ in 0..2 {
            ledger.record_failure_at("peer-a", now);
        }
        assert!(
            !ledger.is_parked_at("peer-a", now),
            "two failures is below the threshold"
        );

        ledger.record_failure_at("peer-a", now);
        assert!(
            ledger.is_parked_at("peer-a", now),
            "the third failure parks it"
        );
        assert_eq!(ledger.parked(), 1);
    }

    #[test]
    fn a_parked_provider_becomes_eligible_after_the_cooldown() {
        let ledger = ledger(1);
        let now = Instant::now();
        ledger.record_failure_at("peer-a", now);

        assert!(ledger.is_parked_at("peer-a", now));
        assert!(ledger.is_parked_at("peer-a", now + PARK_INITIAL - Duration::from_millis(1)));
        assert!(!ledger.is_parked_at("peer-a", now + PARK_INITIAL));

        // The failure count survives the cooldown, so the next park is longer.
        ledger.record_failure_at("peer-a", now + PARK_INITIAL);
        assert!(ledger.is_parked_at("peer-a", now + PARK_INITIAL));
        assert!(
            ledger.is_parked_at("peer-a", now + PARK_INITIAL + PARK_INITIAL),
            "the second park doubles the cooldown"
        );
    }

    #[test]
    fn a_success_clears_the_provider_state() {
        let ledger = ledger(1);
        let now = Instant::now();
        ledger.record_failure_at("peer-a", now);
        assert!(ledger.is_parked_at("peer-a", now));

        ledger.record_success("peer-a");
        assert_eq!(ledger.tracked(), 0);
        assert!(!ledger.is_parked_at("peer-a", now));
    }

    #[test]
    fn the_ledger_never_tracks_more_than_the_cap() {
        let ledger = ledger(1);
        let now = Instant::now();
        for i in 0..(MAX_TRACKED_PEERS * 3) {
            ledger.record_failure_at(
                &format!("peer-{i:04}"),
                now + Duration::from_millis(i as u64),
            );
        }

        assert_eq!(
            ledger.tracked(),
            MAX_TRACKED_PEERS,
            "retry state must stay bounded however many peers fail"
        );
        // The most recent failures are the ones kept.
        assert!(ledger.is_parked_at(
            &format!("peer-{:04}", MAX_TRACKED_PEERS * 3 - 1),
            now + Duration::from_secs(1)
        ));
        assert!(!ledger.is_parked_at("peer-0000", now + Duration::from_secs(1)));
    }

    #[test]
    fn the_cooldown_is_capped() {
        let ledger = ledger(1);
        let mut now = Instant::now();
        for _ in 0..20 {
            ledger.record_failure_at("peer-a", now);
            now += PARK_MAX;
        }

        ledger.record_failure_at("peer-a", now);
        assert!(
            ledger.is_parked_at("peer-a", now + PARK_MAX - Duration::from_millis(1)),
            "the cooldown never exceeds PARK_MAX"
        );
        assert!(!ledger.is_parked_at("peer-a", now + PARK_MAX));
    }
}
