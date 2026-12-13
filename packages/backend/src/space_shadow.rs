//! The byte-plane shadow: the target rule observed beside the projected-grant
//! gate, never in place of it.
//!
//! The projected-grant gate stays authoritative; nothing here changes a fetch
//! outcome. For every gate decision the shadow computes the target rule — the
//! requester is denied only when it is on the deny input of every Space whose
//! content references the hash — and records the comparison in a bounded ring.
//!
//! A gate store error is a fault, counted apart. The sample hand-off never
//! blocks and an overflow drops the sample and counts the drop, so serving
//! stays independent of control-plane liveness.
//!
//! Spec: specs/authorization.md § "Space Control Plane" [AUTH-047]

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tokio::sync::mpsc;

use crate::blob_auth::{BlobAccessDecision, ShareId};

/// The number of recent samples the ring keeps.
pub const SAMPLE_RING: usize = 32;

/// The number of samples one hand-off may queue before drops are counted.
pub const CHANNEL_CAPACITY: usize = 64;

/// The input label the deny projection carries in rung 3b.
pub const INPUT_LABEL: &str = "revocation-projection";

/// How one gate decision compares with the target rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShadowClass {
    /// The gate allows and the target rule denies: a security disagreement.
    SecurityDisagreement,
    /// The gate denies and the target rule allows: expected before heads.
    ExpectedDivergence,
    /// Both allow or both deny.
    Agreement,
    /// The gate could not decide.
    Fault,
}

/// Why an expected divergence happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShadowReason {
    /// The peer holds no grant for a Space that references the hash.
    NoProjection,
    /// No deny input was held for the hash.
    NoHead,
}

/// One compared gate decision.
#[derive(Debug, Clone, Serialize)]
pub struct ShadowSample {
    pub requester: String,
    pub class: ShadowClass,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<ShadowReason>,
    pub input: &'static str,
    pub referencing_spaces: usize,
    pub denied_spaces: usize,
}

impl ShadowSample {
    pub fn new(
        requester: impl Into<String>,
        class: ShadowClass,
        reason: Option<ShadowReason>,
        referencing_spaces: usize,
        denied_spaces: usize,
    ) -> Self {
        Self {
            requester: requester.into(),
            class,
            reason,
            input: INPUT_LABEL,
            referencing_spaces,
            denied_spaces,
        }
    }
}

/// The diagnostics view: counters per class and reason, plus the recent
/// samples.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ShadowState {
    pub security_disagreements: u64,
    pub expected_divergences: u64,
    pub agreement: u64,
    pub faults: u64,
    pub reason_no_projection: u64,
    pub reason_no_head: u64,
    pub dropped: u64,
    pub input: &'static str,
    pub samples: Vec<ShadowSample>,
}

impl ShadowState {
    fn record(&mut self, sample: ShadowSample) {
        match sample.class {
            ShadowClass::SecurityDisagreement => {
                self.security_disagreements = self.security_disagreements.saturating_add(1)
            }
            ShadowClass::ExpectedDivergence => {
                self.expected_divergences = self.expected_divergences.saturating_add(1);
                match sample.reason {
                    Some(ShadowReason::NoProjection) => {
                        self.reason_no_projection = self.reason_no_projection.saturating_add(1)
                    }
                    Some(ShadowReason::NoHead) => {
                        self.reason_no_head = self.reason_no_head.saturating_add(1)
                    }
                    None => {}
                }
            }
            ShadowClass::Agreement => self.agreement = self.agreement.saturating_add(1),
            ShadowClass::Fault => self.faults = self.faults.saturating_add(1),
        }
        if self.samples.len() == SAMPLE_RING {
            self.samples.remove(0);
        }
        self.samples.push(sample);
    }
}

/// The shadow's hand-off and its ring.
#[derive(Clone)]
pub struct SpaceShadow {
    tx: mpsc::Sender<ShadowSample>,
    state: Arc<Mutex<ShadowState>>,
    dropped: Arc<AtomicU64>,
}

impl SpaceShadow {
    /// Starts the hand-off and the consumer that folds samples into the ring.
    pub fn start() -> (Self, tokio::task::JoinHandle<()>) {
        Self::with_capacity(CHANNEL_CAPACITY)
    }

    /// A shadow whose hand-off holds at most `capacity` samples.
    pub fn with_capacity(capacity: usize) -> (Self, tokio::task::JoinHandle<()>) {
        let (tx, mut rx) = mpsc::channel::<ShadowSample>(capacity.max(1));
        let state = Arc::new(Mutex::new(ShadowState {
            input: INPUT_LABEL,
            ..ShadowState::default()
        }));
        let dropped = Arc::new(AtomicU64::new(0));
        let ring = state.clone();
        let drops = dropped.clone();
        let handle = tokio::spawn(async move {
            while let Some(sample) = rx.recv().await {
                ring.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .record(sample);
            }
            drops.fetch_add(1, Ordering::Relaxed);
        });
        (Self { tx, state, dropped }, handle)
    }

    /// Hands one comparison to the ring without waiting.
    ///
    /// Returns false when the hand-off was full; the drop is counted.
    pub fn record(&self, sample: ShadowSample) -> bool {
        match self.tx.try_send(sample) {
            Ok(()) => true,
            Err(_) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                false
            }
        }
    }

    /// The current diagnostics view.
    pub async fn snapshot(&self) -> ShadowState {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        state.dropped = self.dropped.load(Ordering::Relaxed);
        state
    }

    /// Samples dropped because the hand-off was full or closed.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

/// Compares one gate decision with the target rule.
///
/// `shares` are the Spaces whose content references the hash; `denied` are the
/// Spaces the requester is on the deny input of.
pub fn classify(
    gate: BlobAccessDecision,
    shares: &[ShareId],
    denied: &BTreeSet<ShareId>,
) -> (ShadowClass, Option<ShadowReason>) {
    if gate == BlobAccessDecision::DenyStoreError {
        return (ShadowClass::Fault, None);
    }
    // Denied only when the requester is on the deny input of every Space that
    // references the hash; with no referencing Space there is no deny input to
    // read, which the ring records as `no-head`.
    let target_allows = shares.is_empty() || !shares.iter().all(|share| denied.contains(share));
    match (gate.is_allowed(), target_allows) {
        (true, true) | (false, false) => (ShadowClass::Agreement, None),
        (true, false) => (ShadowClass::SecurityDisagreement, None),
        (false, true) => {
            let reason = match gate {
                BlobAccessDecision::DenyNoGrant => ShadowReason::NoProjection,
                _ => ShadowReason::NoHead,
            };
            (ShadowClass::ExpectedDivergence, Some(reason))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CHANNEL_CAPACITY, SAMPLE_RING, ShadowClass, ShadowReason, ShadowSample, SpaceShadow,
        classify,
    };
    use crate::blob_auth::{BlobAccessDecision, ShareId};
    use std::collections::BTreeSet;

    const A_HEX: &str = "1111111111111111111111111111111111111111111111111111111111111111";
    const B_HEX: &str = "2222222222222222222222222222222222222222222222222222222222222222";

    fn a() -> ShareId {
        ShareId::from_share_id(A_HEX)
    }

    fn b() -> ShareId {
        ShareId::from_share_id(B_HEX)
    }

    #[test]
    fn agreement_is_both_allow_or_both_deny() {
        let shares = [a()];
        let none = BTreeSet::new();
        assert_eq!(
            classify(BlobAccessDecision::Allow, &shares, &none),
            (ShadowClass::Agreement, None)
        );
        let all: BTreeSet<ShareId> = [a()].into_iter().collect();
        assert_eq!(
            classify(BlobAccessDecision::DenyNoGrant, &shares, &all),
            (ShadowClass::Agreement, None)
        );
    }

    #[test]
    fn a_gate_allow_over_a_denied_holder_is_a_security_disagreement() {
        let shares = [a(), b()];
        let all: BTreeSet<ShareId> = [a(), b()].into_iter().collect();
        assert_eq!(
            classify(BlobAccessDecision::Allow, &shares, &all),
            (ShadowClass::SecurityDisagreement, None)
        );
        let one: BTreeSet<ShareId> = [a()].into_iter().collect();
        assert_eq!(
            classify(BlobAccessDecision::Allow, &shares, &one),
            (ShadowClass::Agreement, None),
            "one referencing Space without the denial keeps the target rule allowing"
        );
    }

    #[test]
    fn a_non_grant_holder_is_an_expected_divergence_no_projection() {
        let shares = [a()];
        let none = BTreeSet::new();
        assert_eq!(
            classify(BlobAccessDecision::DenyNoGrant, &shares, &none),
            (
                ShadowClass::ExpectedDivergence,
                Some(ShadowReason::NoProjection)
            )
        );
        assert_eq!(
            classify(BlobAccessDecision::DenyUnknownHash, &shares, &none),
            (ShadowClass::ExpectedDivergence, Some(ShadowReason::NoHead))
        );
        assert_eq!(
            classify(BlobAccessDecision::DenyUnknownHash, &[], &none),
            (ShadowClass::ExpectedDivergence, Some(ShadowReason::NoHead)),
            "a hash no Space references has no deny input to read"
        );
    }

    #[test]
    fn a_gate_store_error_is_a_fault_not_a_class() {
        assert_eq!(
            classify(BlobAccessDecision::DenyStoreError, &[a()], &BTreeSet::new()),
            (ShadowClass::Fault, None)
        );
    }

    #[tokio::test]
    async fn the_ring_is_bounded_and_keeps_the_newest_samples() {
        let (shadow, handle) = SpaceShadow::start();
        let total = SAMPLE_RING + 8;
        for index in 0..total {
            assert!(shadow.record(ShadowSample::new(
                format!("peer-{index}"),
                ShadowClass::Agreement,
                None,
                1,
                0,
            )));
        }
        // Let the consumer fold every queued sample.
        for _ in 0..100 {
            if shadow.snapshot().await.agreement as usize == total {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        let state = shadow.snapshot().await;
        assert_eq!(state.agreement as usize, total);
        assert_eq!(state.samples.len(), SAMPLE_RING, "the ring is bounded");
        assert_eq!(
            state.samples.last().expect("a sample").requester,
            format!("peer-{}", total - 1),
            "the newest sample is kept"
        );
        let json = serde_json::to_string(&state).expect("serialize");
        assert!(
            json.len() < 16 * 1024,
            "a full ring stays far inside the bundle cap, got {} bytes",
            json.len()
        );
        handle.abort();
    }

    #[tokio::test]
    async fn an_overflow_is_dropped_and_counted() {
        let (shadow, handle) = SpaceShadow::with_capacity(1);
        assert!(shadow.record(ShadowSample::new("a", ShadowClass::Agreement, None, 0, 0)));
        assert!(
            !shadow.record(ShadowSample::new("b", ShadowClass::Agreement, None, 0, 0)),
            "the second sample overflows a hand-off of one"
        );
        assert_eq!(shadow.dropped(), 1);
        handle.abort();
        let _ = CHANNEL_CAPACITY;
    }
}
