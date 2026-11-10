//! Sort-merge reconciliation engine for mirror synchronization.
//!
//! Both inputs must arrive in ascending `relative_path` order; the merge then
//! keeps only the two stream heads in memory (O(1) per step). Raw cursors must
//! use `ORDER BY relative_path ASC`; [`plan_reconciliation`] sorts convenience
//! inputs itself.
//!
//! Rename detection uses a bounded hash→path buffer; when it fills, excess pairs
//! degrade to Delete + Create without losing correctness. The
//! `rename_buffer_limit` doc below states the memory bound.
//!
//! Known hazards: a watcher push does not update `mirror_state`, so the first
//! read-sync can re-create an existing file (idempotent); concurrent writes are
//! resolved by iroh-docs last-writer-wins and the loser is silently overwritten.
//!
//! Semantics and IDs: `specs/sync-reconciliation.md`.

use serde::{Deserialize, Serialize};

mod engine;
mod plan;
mod streaming;

pub use engine::{
    IncomingManifestEntry, ReconciliationAction, ReconciliationEvent, SortMergeReconciler,
};
pub use plan::{
    ReconciliationInput, ReconciliationPlan, plan_reconciliation, plan_reconciliation_from_cursor,
    plan_reconciliation_from_cursor_with_config, plan_reconciliation_with_config,
};
pub use streaming::reconcile_sorted;

/// Configures memory and behaviour tradeoffs for the reconciliation engine.
///
/// Tune for your deployment context:
/// - **Desktop / server**: keep defaults, raise `rename_buffer_limit` if batch
///   renaming thousands of files is common.
/// - **Mobile / embedded**: call `ReconcilerConfig::low_memory()` to disable
///   rename detection and use the smallest possible buffers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReconcilerConfig {
    /// Detect batch renames by matching Delete/Create pairs with identical content hashes.
    ///
    /// When enabled, a file removed at path A and a new file at path B with the same
    /// content hash produce a single `Rename { from: A, to: B }` event instead of
    /// separate `Delete(A)` + `Create(B)`. This avoids re-downloading unchanged content.
    ///
    /// Cost: O(renamed_count) memory in the rename buffers (bounded by
    /// `rename_buffer_limit`). When the buffer is full, excess pairs degrade to plain
    /// Delete + Create actions — correctness is preserved, rename detection is not.
    pub detect_renames: bool,

    /// Maximum number of pending delete-or-create entries buffered for rename detection.
    ///
    /// Each buffered entry is approximately 200–400 bytes (path + hash string).
    /// When this limit is reached, further unmatched pairs are emitted immediately as
    /// plain Delete/Create actions.
    ///
    /// | Deployment         | Suggested value |
    /// |--------------------|----------------|
    /// | Mobile / embedded  | 0 – 500         |
    /// | Desktop default    | 10_000          |
    /// | Server / large NAS | 100_000+        |
    pub rename_buffer_limit: usize,
}

impl Default for ReconcilerConfig {
    fn default() -> Self {
        Self {
            detect_renames: true,
            rename_buffer_limit: 10_000,
        }
    }
}

impl ReconcilerConfig {
    /// Configuration tuned for memory-constrained environments (mobile, embedded).
    /// Disables rename detection; no extra buffers are allocated.
    pub fn low_memory() -> Self {
        Self {
            detect_renames: false,
            rename_buffer_limit: 0,
        }
    }
}
