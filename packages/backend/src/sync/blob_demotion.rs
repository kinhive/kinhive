//! Bounded per-`(provider, hash)` demotion for providers that answer "I do not
//! have this blob".
//!
//! A provider that accepted a get request and could not serve the entry reports
//! `ERR_INTERNAL` — the same code a genuinely broken provider returns, because
//! `export_bao_impl` answers `NotFound` for a missing entry and
//! `HandleGetError::code()` maps every non-`ClientError` to `ERR_INTERNAL`
//! (iroh-blobs). Selective sync makes that answer normal: a peer holds the
//! manifest of a Space without holding every blob in it.
//!
//! The signal is therefore recorded here, keyed by `(provider, hash)`, and not
//! in [`PeerRetryLedger`](crate::sync::retry_ledger::PeerRetryLedger): the
//! ledger is keyed by provider alone and its SYNC-009 contract means "peer
//! unreachable", which a peer that answers promptly is not.
//!
//! The set is bounded in both directions: an entry expires after
//! [`DEMOTION_TTL`], and the set holds at most [`MAX_DEMOTED_PAIRS`] pairs,
//! evicting the least recently demoted when a new pair arrives at the cap.
//!
//! Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-013)

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a `(provider, hash)` pair stays demoted.
pub const DEMOTION_TTL: Duration = Duration::from_secs(300);

/// Maximum number of `(provider, hash)` pairs the set holds.
///
/// A node that mirrors a selected-out subset of a large Space can meet many
/// such pairs, so the bound is on pairs rather than on providers.
pub const MAX_DEMOTED_PAIRS: usize = 256;

#[derive(Debug, Clone)]
struct DemotedPair {
    demoted_at: Instant,
    /// Monotonic stamp of the last demotion, used to evict the least recently
    /// demoted pair at the cap.
    touched: u64,
}

#[derive(Debug, Default)]
struct Inner {
    pairs: HashMap<(String, String), DemotedPair>,
    clock: u64,
}

/// `(provider, hash)` pairs a provider has answered "I do not have this blob"
/// for, with a TTL and a hard cap.
#[derive(Debug, Clone, Default)]
pub struct BlobDemotionSet {
    inner: Arc<Mutex<Inner>>,
}

impl BlobDemotionSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `provider` is demoted for `hash` right now. An expired pair is
    /// dropped on observation, so the set does not need a sweeper.
    pub fn is_demoted(&self, provider: &str, hash: &str) -> bool {
        self.is_demoted_at(provider, hash, Instant::now())
    }

    fn is_demoted_at(&self, provider: &str, hash: &str, now: Instant) -> bool {
        let mut inner = self.inner.lock().expect("demotion set poisoned");
        let key = (provider.to_owned(), hash.to_owned());
        let Some(pair) = inner.pairs.get(&key) else {
            return false;
        };
        if now.saturating_duration_since(pair.demoted_at) < DEMOTION_TTL {
            return true;
        }
        inner.pairs.remove(&key);
        false
    }

    /// Demote `provider` for `hash` only. Any other pair it is demoted for is
    /// left alone.
    pub fn demote(&self, provider: &str, hash: &str) {
        self.demote_at(provider, hash, Instant::now());
    }

    fn demote_at(&self, provider: &str, hash: &str, now: Instant) {
        let mut inner = self.inner.lock().expect("demotion set poisoned");
        let key = (provider.to_owned(), hash.to_owned());
        if !inner.pairs.contains_key(&key) && inner.pairs.len() >= MAX_DEMOTED_PAIRS {
            evict_least_recent(&mut inner);
        }
        inner.clock = inner.clock.saturating_add(1);
        let touched = inner.clock;
        inner.pairs.insert(
            key,
            DemotedPair {
                demoted_at: now,
                touched,
            },
        );
    }

    /// Clear the demotion of `provider` for `hash` only: a success on one hash
    /// says nothing about the others.
    pub fn clear(&self, provider: &str, hash: &str) {
        let mut inner = self.inner.lock().expect("demotion set poisoned");
        inner.pairs.remove(&(provider.to_owned(), hash.to_owned()));
    }

    /// Number of pairs currently held, expired ones included.
    pub fn tracked(&self) -> usize {
        self.inner
            .lock()
            .expect("demotion set poisoned")
            .pairs
            .len()
    }
}

/// Drop the pair demoted longest ago; the cap is a bound, not a statement about
/// which pair matters.
fn evict_least_recent(inner: &mut Inner) {
    let oldest = inner
        .pairs
        .iter()
        .min_by_key(|(_, pair)| pair.touched)
        .map(|(key, _)| key.clone());
    if let Some(key) = oldest {
        inner.pairs.remove(&key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A demoted pair is skipped for the TTL and eligible again afterwards.
    ///
    /// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-013)
    #[test]
    fn a_demoted_pair_expires_after_the_ttl() {
        let set = BlobDemotionSet::new();
        let now = Instant::now();
        set.demote_at("peer-a", "hash-1", now);

        assert!(set.is_demoted_at("peer-a", "hash-1", now));
        assert!(set.is_demoted_at(
            "peer-a",
            "hash-1",
            now + DEMOTION_TTL - Duration::from_millis(1)
        ));
        assert!(!set.is_demoted_at("peer-a", "hash-1", now + DEMOTION_TTL));
        assert_eq!(
            set.tracked(),
            0,
            "an expired pair is dropped on observation"
        );
    }

    /// The pair is the key: demoting one hash leaves the provider eligible for
    /// every other hash, and clearing one hash clears nothing else.
    ///
    /// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-013)
    #[test]
    fn demotion_is_per_hash() {
        let set = BlobDemotionSet::new();
        set.demote("peer-a", "hash-1");

        assert!(set.is_demoted("peer-a", "hash-1"));
        assert!(!set.is_demoted("peer-a", "hash-2"));
        assert!(!set.is_demoted("peer-b", "hash-1"));

        set.demote("peer-a", "hash-2");
        set.clear("peer-a", "hash-1");
        assert!(!set.is_demoted("peer-a", "hash-1"));
        assert!(
            set.is_demoted("peer-a", "hash-2"),
            "a success on one hash must not clear another"
        );
    }

    /// The set never holds more than the cap and keeps the most recent pairs.
    ///
    /// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-013)
    #[test]
    fn the_set_is_bounded_and_evicts_the_least_recent() {
        let set = BlobDemotionSet::new();
        for i in 0..(MAX_DEMOTED_PAIRS * 2) {
            set.demote("peer-a", &format!("hash-{i:04}"));
        }

        assert_eq!(
            set.tracked(),
            MAX_DEMOTED_PAIRS,
            "the set must stay bounded however many pairs are demoted"
        );
        assert!(set.is_demoted("peer-a", &format!("hash-{:04}", MAX_DEMOTED_PAIRS * 2 - 1)));
        assert!(!set.is_demoted("peer-a", "hash-0000"));
    }
}
