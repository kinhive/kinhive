//! Read-only mirror synchronization.
//!
//! This module manages the lifecycle and progress of read-only (subscriber) mirrors,
//! which download shared files from a peer and apply them locally.
//!
//! ## Architecture
//!
//! - **ReadSyncManager**: Lifecycle management for sync background tasks (one per document)
//! - **SyncProgress**: Real-time progress state (phase, item counts, error messages)
//! - **ProgressThrottle**: Rate-limiting gate to avoid flooding progress updates
//!
//! ## Phases
//!
//! Each sync cycle goes through phases:
//! 1. `discovering-local-state`: Scan local files to detect pre-existing collisions
//! 2. `fetching-manifest`: Fetch the shared file list from the peer
//! 3. `applying-plan`: Execute the reconciliation plan (download + apply filesystem ops)
//! 4. `completed` or `error`: Sync finished or encountered a fatal error
//!
//! Per-file errors are recorded as conflicts and processing continues (fault-tolerant).
//!
//! ## Future: Modularization
//!
//! - `sync/runner.rs`: Extract `sync_read_mirror_once`, `start_read_sync_background`
//! - `sync/apply.rs`: Extract filesystem apply logic (FsApplyWork, FsApplyResult)
//! - This module continues to serve as the public API and type definitions.

pub mod apply;
pub mod content_discovery;
pub mod multi_source_download;
pub mod name_map;
pub mod name_policy;
pub mod progress;
pub mod safe_path;
pub mod safe_root;
pub mod wire_path;

pub use apply::{
    ApplyOutcome, FsApplyResultKind, FsApplyWork, apply_batch, apply_batch_with_names,
};
pub use name_map::{CompatEntry, NameMapIndex, resolve_wire_path};
pub use name_policy::{FsCapabilities, LocalNamePolicy, NameMappingReason, NameTarget};
pub use progress::{ProgressThrottle, ReadSyncManager, SyncProgress};
pub use safe_path::{SafePathError, SafeRelativePath};
pub use safe_root::{ContainmentError, LocalRelPath, SafeRoot, WriteMode};
