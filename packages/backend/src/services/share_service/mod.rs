//! Share service: business logic for share lifecycle, sync orchestration, and
//! document-reading helpers.
//!
//! Extracted from `handlers/shares.rs`. Every entry point takes `&AppState` and
//! returns a domain `Result<T>`; the few handlers that answer with a response body
//! build it here so the HTTP layer stays a thin wrapper.

mod access;
mod conflicts;
mod invites;
mod lifecycle;
mod mirror_sync;
mod queries;
mod sync_registration;

pub use conflicts::{resolve_all_conflicts, resolve_conflict};
pub use invites::{IssuedTicket, issue_ticket};
pub use lifecycle::{CreatedShare, create_share, remove_share};
pub use mirror_sync::sync_read_mirror_once;
pub(crate) use mirror_sync::{collect_sync_batch_ops, flush_apply_batch, record_compat_entries};
pub use queries::{
    fetch_meta_sizes, list_spaces, read_doc_string_key, read_meta, resolve_space_author,
    resolve_space_author_from,
};
pub use sync_registration::{
    rebuild_blob_share_index, resume_local_doc_syncs, start_bidirectional_sync,
    start_read_sync_background,
};
