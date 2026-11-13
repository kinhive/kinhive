//! Share-join pipeline facade.
//!
//! The steps live in [`crate::services::join_service`]; this module re-exports
//! them so the existing callers keep resolving `handlers::join_pipeline::<item>`.

pub use crate::services::join_service::*;
