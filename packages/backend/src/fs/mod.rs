//! Filesystem operations and filesystem watching.
//!
//! This module manages:
//! - OS-native filesystem watching via the `notify` crate (primary)
//! - Polling-based fallback via `walkdir::WalkDir`
//!
//! ## Architecture
//!
//! [`WatcherManager`] spawns one background task per document.  It first tries
//! an OS-native watcher ([`notify_adapter`]) with a 500 ms debounce window.
//! If the OS watcher cannot be initialised (e.g. inotify limit reached),
//! it falls back to polling every 2 seconds.

pub mod ignore_patterns;
pub mod notify_adapter;
pub mod selection;
pub mod validation;
pub mod watcher;
pub mod watcher_config;

mod scan;

pub use validation::{
    MountDescriptor, RootPathPurpose, is_writable_root, load_mount_descriptors, validate_root_path,
};
pub use watcher::WatcherManager;
