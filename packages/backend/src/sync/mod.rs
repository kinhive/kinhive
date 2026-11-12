//! Read-only mirror synchronization.
//!
//! A joined Space is a read-only mirror: one background task per document
//! downloads the peer's manifest, reconciles it against local state, and applies
//! the plan. Each cycle runs `discovering-local-state` → `fetching-manifest` →
//! `applying-plan`; per-file errors become conflicts and do not abort the cycle.
//!
//! - [`progress`]: task lifecycle, phase and progress throttling.
//! - [`apply`]: filesystem application of a reconciliation plan.
//! - [`multi_source_download`]: blob fetch across providers.
//! - [`staging`]: on-disk staging of fetched blobs between fetch and apply.
//! - [`retry_ledger`]: bounded per-provider failure bookkeeping.
//! - [`safe_root`] / [`safe_path`] / [`wire_path`]: containment and wire grammar.
//! - [`name_policy`] / [`name_map`]: reversible local-name mapping.
//! - [`content_discovery`]: provider lookup for missing blobs.

pub mod apply;
pub mod content_discovery;
pub mod multi_source_download;
pub mod name_map;
pub mod name_policy;
pub mod progress;
pub mod retry_ledger;
pub mod safe_path;
pub mod safe_root;
pub mod staging;
pub mod wire_path;

pub use apply::{
    ApplyOutcome, FsApplyContent, FsApplyResultKind, FsApplyWork, apply_batch,
    apply_batch_with_names,
};
pub use name_map::{CompatEntry, NameMapIndex, resolve_wire_path};
pub use name_policy::{FsCapabilities, LocalNamePolicy, NameMappingReason, NameTarget};
pub use progress::{ProgressThrottle, ReadSyncManager, SyncProgress};
pub use retry_ledger::PeerRetryLedger;
pub use safe_path::{SafePathError, SafeRelativePath};
pub use safe_root::{ContainmentError, LocalRelPath, SafeRoot, WriteMode};
pub use staging::{BlobStaging, StagedBlob};
