//! Integration tests for multi-source download logic.
//!
//! Tests trust filtering, provider registry queries, and the overall
//! get_bytes_multi_source flow at the integration level using real SQLite
//! stores and content provider registry.
//!
//! Note: Tests cannot exercise actual network downloads (would need multi-peer
//! harness). They verify the registry query + trust filtering + error paths.
//!
//! Spec: specs/sync-reconciliation.md § "Multi-Source Download"

use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use tempfile::{TempDir, tempdir};

use backend_rs::auth::AuthHook;
use backend_rs::domain::event_emitter::emit_strict;
use backend_rs::domain::trust_reducer::TrustEvent;
use backend_rs::mirror_state::MirrorStateStore;
use backend_rs::store::content_provider_registry::{ContentProviderRegistry, DownloadStatsTracker};
use backend_rs::ticket_policy::TicketPolicyEngine;
use backend_rs::ticket_store::SqliteTicketStore;
use backend_rs::{AppState, activity::ActivityStore};

// ── Test Infrastructure ──────────────────────────────────────────────────────

struct TestDownloadState {
    pub state: Arc<AppState>,
    _data_dir: TempDir,
}

impl TestDownloadState {
    async fn new() -> Self {
        let data_dir = tempdir().expect("temp dir");
        let path = data_dir.path();

        std::fs::create_dir_all(path.join("blobs")).unwrap();
        std::fs::create_dir_all(path.join("docs")).unwrap();

        let auth_hook = AuthHook::new();
        let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::N0)
            .relay_mode(iroh::RelayMode::Disabled)
            .hooks(auth_hook.clone())
            .bind()
            .await
            .expect("bind endpoint");

        let fs_store = iroh_blobs::store::fs::FsStore::load(path.join("blobs"))
            .await
            .expect("blob store");
        let blobs_store: iroh_blobs::api::Store = fs_store.into();

        let gossip = iroh_gossip::net::Gossip::builder().spawn(endpoint.clone());
        let docs = iroh_docs::protocol::Docs::persistent(path.join("docs"))
            .spawn(endpoint.clone(), blobs_store.clone(), gossip)
            .await
            .expect("docs");
        let docs_api = Arc::new(docs.api().clone());

        let mirror_state = Arc::new(
            MirrorStateStore::load(path.join("mirror_state.sqlite3"))
                .await
                .unwrap(),
        );
        let ticket_store = Arc::new(
            SqliteTicketStore::load(path.join("tickets.sqlite3"))
                .await
                .unwrap(),
        );
        let policy_engine = Arc::new(TicketPolicyEngine::new().unwrap());

        let watcher_manager =
            backend_rs::fs::WatcherManager::new(docs_api.clone(), mirror_state.clone());
        let read_sync = Arc::new(backend_rs::sync::ReadSyncManager::new());

        auth_hook.set_grant_store(ticket_store.clone());

        let state = Arc::new(AppState {
            config: backend_rs::config::AppConfig::default(),
            our_node_id: endpoint.id().to_string(),
            endpoint,
            docs: docs_api,
            blobs: blobs_store,
            watchers: watcher_manager,
            auth: auth_hook,
            mirror_state,
            read_sync,
            ticket_store,
            policy_engine,
            activity_store: Arc::new(tokio::sync::Mutex::new(ActivityStore::new(200))),
            ticket_seq: Arc::new(AtomicU64::new(1)),
            content_providers: ContentProviderRegistry::new(),
            download_stats: DownloadStatsTracker::new(),
            blob_share_index: backend_rs::blob_auth::BlobShareIndex::new(),
            expiry_notify: Arc::new(tokio::sync::Notify::new()),
        });

        Self {
            state,
            _data_dir: data_dir,
        }
    }

    /// Grant trust from a remote provider to us: can_sync_from for a space.
    async fn grant_trust_from(&self, provider_id: &str, space_id: &str) {
        let grantee = &self.state.our_node_id;
        let event = backend_rs::domain::event_emitter::trust_event(
            format!("{provider_id}:{grantee}"),
            TrustEvent::SpaceTrustGranted {
                granter_node_id: provider_id.to_string(),
                grantee_node_id: grantee.to_string(),
                space_id: space_id.to_string(),
                capabilities: backend_rs::domain::trust_reducer::TrustCaps {
                    can_sync_from: true,
                    can_announce_to: false,
                    can_discover: false,
                },
            },
        );
        emit_strict(&self.state.ticket_store, &[event])
            .await
            .expect("emit trust event");
    }

    /// Grant trust from a provider WITHOUT can_sync_from (has other caps only).
    async fn grant_trust_no_sync_from(&self, provider_id: &str, space_id: &str) {
        let grantee = &self.state.our_node_id;
        let event = backend_rs::domain::event_emitter::trust_event(
            format!("{provider_id}:{grantee}"),
            TrustEvent::SpaceTrustGranted {
                granter_node_id: provider_id.to_string(),
                grantee_node_id: grantee.to_string(),
                space_id: space_id.to_string(),
                capabilities: backend_rs::domain::trust_reducer::TrustCaps {
                    can_sync_from: false,
                    can_announce_to: true,
                    can_discover: false,
                },
            },
        );
        emit_strict(&self.state.ticket_store, &[event])
            .await
            .expect("emit trust event");
    }
}

// ── Tests ────────────────────────────────────────────────────────────────────

/// When no providers are registered, multi-source download fails with a clear error.
#[tokio::test]
async fn no_providers_returns_error() {
    let t = TestDownloadState::new().await;

    // Use a fake hash (valid hex for blake3)
    let fake_hash = "0".repeat(64);
    let result = backend_rs::sync::multi_source_download::get_bytes_multi_source(
        &t.state, "space-1", &fake_hash,
    )
    .await;

    assert!(result.is_err());
    let err_msg = result.unwrap_err().to_string();
    assert!(
        err_msg.contains("no providers known"),
        "unexpected error: {err_msg}"
    );
}

/// When providers are registered but none have can_sync_from trust, download fails.
#[tokio::test]
async fn untrusted_providers_are_filtered_out() {
    let t = TestDownloadState::new().await;
    let fake_hash = "a".repeat(64);

    // Register a provider in the registry.
    t.state
        .content_providers
        .register("space-1", &fake_hash, "provider-untrusted")
        .await;

    // Grant trust WITHOUT can_sync_from.
    t.grant_trust_no_sync_from("provider-untrusted", "space-1")
        .await;

    let result = backend_rs::sync::multi_source_download::get_bytes_multi_source(
        &t.state, "space-1", &fake_hash,
    )
    .await;

    assert!(result.is_err());
    let err_msg = result.unwrap_err().to_string();
    assert!(
        err_msg.contains("no trusted providers"),
        "unexpected error: {err_msg}"
    );
}

/// Providers with no trust state are excluded (trust is required).
#[tokio::test]
async fn providers_without_trust_state_are_excluded() {
    let t = TestDownloadState::new().await;
    let fake_hash = "b".repeat(64);

    // Register a provider but don't create any trust state for them.
    t.state
        .content_providers
        .register("space-1", &fake_hash, "provider-no-trust")
        .await;

    let result = backend_rs::sync::multi_source_download::get_bytes_multi_source(
        &t.state, "space-1", &fake_hash,
    )
    .await;

    // Should fail with "no trusted providers" since no trust state exists.
    assert!(result.is_err());
    let err_msg = result.unwrap_err().to_string();
    assert!(
        err_msg.contains("no trusted providers"),
        "expected trust filter error: {err_msg}"
    );
}

/// Trusted providers pass the filter and proceed to download attempt.
#[tokio::test]
async fn trusted_provider_passes_filter() {
    let t = TestDownloadState::new().await;
    let fake_hash = "c".repeat(64);

    // Register provider and grant can_sync_from.
    t.state
        .content_providers
        .register("space-1", &fake_hash, "provider-trusted")
        .await;
    t.grant_trust_from("provider-trusted", "space-1").await;

    let result = backend_rs::sync::multi_source_download::get_bytes_multi_source(
        &t.state, "space-1", &fake_hash,
    )
    .await;

    // Fails at connection (not a real node) but trust filtering succeeded.
    assert!(result.is_err());
    let err_msg = result.unwrap_err().to_string();
    assert!(
        !err_msg.contains("no trusted providers"),
        "should not be filtered: {err_msg}"
    );
}

/// Download stats tracker records successes and failures correctly.
#[tokio::test]
async fn download_stats_recording() {
    let tracker = DownloadStatsTracker::new();

    tracker
        .record_success("peer-a", std::time::Duration::from_millis(150))
        .await;
    tracker
        .record_success("peer-a", std::time::Duration::from_millis(250))
        .await;
    tracker.record_failure("peer-a").await;
    tracker
        .record_success("peer-b", std::time::Duration::from_millis(80))
        .await;

    let stats_a = tracker.stats_for("peer-a").await.unwrap();
    assert_eq!(stats_a.successes, 2);
    assert_eq!(stats_a.failures, 1);
    // Average of 150ms and 250ms = 200ms
    assert!((stats_a.avg_latency_ms - 200.0).abs() < 1.0);

    let stats_b = tracker.stats_for("peer-b").await.unwrap();
    assert_eq!(stats_b.successes, 1);
    assert_eq!(stats_b.failures, 0);
    assert!((stats_b.avg_latency_ms - 80.0).abs() < 1.0);

    // Unknown provider returns None.
    assert!(tracker.stats_for("unknown").await.is_none());

    let all = tracker.all_stats().await;
    assert_eq!(all.len(), 2);
}

/// Local blob store hit returns immediately without querying providers.
#[tokio::test]
async fn local_store_hit_skips_providers() {
    let t = TestDownloadState::new().await;

    // Add a blob to the local store.
    let content = bytes::Bytes::from_static(b"hello multi-source");
    let tag = t
        .state
        .blobs
        .add_bytes(content.clone())
        .temp_tag()
        .await
        .expect("add blob");

    let hash_str = tag.hash().to_string();

    // Don't register any providers — local store should suffice.
    let result = backend_rs::sync::multi_source_download::get_bytes_multi_source(
        &t.state, "space-1", &hash_str,
    )
    .await;

    assert!(result.is_ok());
    let (bytes, was_remote) = result.unwrap();
    assert_eq!(bytes.as_ref(), b"hello multi-source");
    assert!(!was_remote, "local hit should not be flagged as remote");
}

/// Configurable max concurrent downloads is respected (verifies AppConfig wiring).
#[tokio::test]
async fn config_max_concurrent_downloads_defaults_to_3() {
    let config = backend_rs::config::AppConfig::default();
    assert_eq!(config.max_concurrent_downloads, 3);
}
