//! Streaming reconciliation entry point.
//!
//! Yields [`ReconciliationEvent`]s one at a time with O(1) per-step memory
//! overhead. Both iterators must be pre-sorted in ascending order by
//! `relative_path`; see the [`crate::reconciler`] module docs for the
//! precondition and known hazards.

use super::ReconcilerConfig;
use super::engine::{IncomingManifestEntry, ReconciliationEvent, SortMergeReconciler};
use crate::fs::ignore_patterns::SelectionMatcher;
use crate::mirror_state::MirrorEntry;
use std::collections::HashSet;

/// Streaming reconciliation for large or memory-constrained datasets.
///
/// Use [`crate::reconciler::plan_reconciliation`] when sorting convenience
/// inputs is acceptable.
pub fn reconcile_sorted<T, M>(
    config: ReconcilerConfig,
    share_id: String,
    tracked: T,
    manifest: M,
    local_extras: HashSet<String>,
    selection: SelectionMatcher,
) -> impl Iterator<Item = ReconciliationEvent>
where
    T: Iterator<Item = MirrorEntry>,
    M: Iterator<Item = IncomingManifestEntry>,
{
    SortMergeReconciler::new(share_id, tracked, manifest, local_extras, selection, config)
}
