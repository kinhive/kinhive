//! Filesystem operations and filesystem watching.
//!
//! This module manages:
//! - Polling-based filesystem watchers for changes (WatcherManager)
//! - Future: OS-native watching via `notify` crate
//!
//! ## Architecture
//!
//! The WatcherManager spawns one background task per document, which polls the
//! filesystem on a 2-second interval and syncs changes into Iroh documents.
//!
//! See migrate TODO: https://github.com/[repo]/todos/notify-integration.md
//! for plans to replace polling with OS-native events.

pub mod watcher;

pub use watcher::WatcherManager;
