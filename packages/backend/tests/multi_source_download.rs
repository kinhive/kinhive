//! Integration tests for multi-source download logic.
//!
//! Tests trust filtering, provider registry queries, and the overall
//! get_bytes_multi_source flow at the integration level using real SQLite
//! stores and content provider registry.
//!
//! Note: Tests cannot exercise actual network downloads (would need multi-peer
//! harness). They verify the registry query + trust filtering + error paths.
//!
//! Spec: specs/sync-reconciliation.md § "Content Provider Registry"

use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use tempfile::{TempDir, tempdir};

use kinhive_backend::auth::AuthHook;
use kinhive_backend::domain::event_emitter::emit_strict;
use kinhive_backend::domain::trust_reducer::TrustEvent;
use kinhive_backend::mirror_state::MirrorStateStore;
use kinhive_backend::store::content_provider_registry::{
    ContentProviderRegistry, DownloadStatsTracker,
};
use kinhive_backend::ticket_policy::TicketPolicyEngine;
use kinhive_backend::ticket_store::SqliteTicketStore;
use kinhive_backend::{AppState, activity::ActivityStore};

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

        let blob_share_index = kinhive_backend::blob_auth::BlobShareIndex::new();
        let watcher_manager = kinhive_backend::fs::WatcherManager::new(
            docs_api.clone(),
            mirror_state.clone(),
            blob_share_index.clone(),
        );
        let read_sync = Arc::new(kinhive_backend::sync::ReadSyncManager::new());

        auth_hook.set_grant_store(ticket_store.clone());

        let content_downloader =
            kinhive_backend::sync::multi_source_download::build_content_downloader(
                &blobs_store,
                &endpoint,
                &kinhive_backend::config::AppConfig::default(),
            );
        let state = Arc::new(AppState {
            config: kinhive_backend::config::AppConfig::default(),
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
            content_downloader,
            blob_share_index,
            expiry_notify: Arc::new(tokio::sync::Notify::new()),
            compaction_tracker: Arc::new(kinhive_backend::services::compaction::IdleTracker::new()),
        });

        Self {
            state,
            _data_dir: data_dir,
        }
    }

    /// Grant trust from a remote provider to us: can_sync_from for a space.
    async fn grant_trust_from(&self, provider_id: &str, space_id: &str) {
        let grantee = &self.state.our_node_id;
        let event = kinhive_backend::domain::event_emitter::trust_event(
            format!("{provider_id}:{grantee}"),
            TrustEvent::SpaceTrustGranted {
                granter_node_id: provider_id.to_string(),
                grantee_node_id: grantee.to_string(),
                space_id: space_id.to_string(),
                capabilities: kinhive_backend::domain::trust_reducer::TrustCaps {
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
        let event = kinhive_backend::domain::event_emitter::trust_event(
            format!("{provider_id}:{grantee}"),
            TrustEvent::SpaceTrustGranted {
                granter_node_id: provider_id.to_string(),
                grantee_node_id: grantee.to_string(),
                space_id: space_id.to_string(),
                capabilities: kinhive_backend::domain::trust_reducer::TrustCaps {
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
/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [FETCH-002]
#[tokio::test]
async fn no_providers_returns_error() {
    let t = TestDownloadState::new().await;

    // Use a fake hash (valid hex for blake3)
    let fake_hash = "0".repeat(64);
    let result = kinhive_backend::sync::multi_source_download::get_bytes_multi_source(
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
/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [FETCH-001]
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

    let result = kinhive_backend::sync::multi_source_download::get_bytes_multi_source(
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
/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [FETCH-001]
#[tokio::test]
async fn providers_without_trust_state_are_excluded() {
    let t = TestDownloadState::new().await;
    let fake_hash = "b".repeat(64);

    // Register a provider but don't create any trust state for them.
    t.state
        .content_providers
        .register("space-1", &fake_hash, "provider-no-trust")
        .await;

    let result = kinhive_backend::sync::multi_source_download::get_bytes_multi_source(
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
/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [FETCH-001]
#[tokio::test]
async fn trusted_provider_passes_filter() {
    let t = TestDownloadState::new().await;
    let fake_hash = "c".repeat(64);
    let unreachable = iroh::SecretKey::from_bytes(&[7u8; 32]).public().to_string();

    // Register provider and grant can_sync_from.
    t.state
        .content_providers
        .register("space-1", &fake_hash, &unreachable)
        .await;
    t.grant_trust_from(&unreachable, "space-1").await;

    let result = kinhive_backend::sync::multi_source_download::get_bytes_multi_source(
        &t.state, "space-1", &fake_hash,
    )
    .await;

    // Fails at connection (no such node is reachable) but trust filtering succeeded.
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
/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [FETCH-002]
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
    let result = kinhive_backend::sync::multi_source_download::get_bytes_multi_source(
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
    let config = kinhive_backend::config::AppConfig::default();
    assert_eq!(config.max_concurrent_downloads, 3);
}

// ── Announcement Scoping (Story 18 AC) ───────────────────────────────
//
// These tests assert the trust-cache-only invariant of `eligible_announce_targets`:
// a peer ends up in the announcement target list if *we* (as granter) have issued
// them an outgoing trust grant whose effective caps for the given space include
// `can_announce_to`. No iroh sockets needed — we exercise the same trust query
// the production `announce_content_to_peers` path uses.

impl TestDownloadState {
    /// Issue an outgoing trust grant FROM us TO `peer_id` for `space_id`.
    /// `caps` controls which capabilities are set.
    async fn grant_outgoing_trust(
        &self,
        peer_id: &str,
        space_id: &str,
        caps: kinhive_backend::domain::trust_reducer::TrustCaps,
    ) {
        let granter = &self.state.our_node_id;
        let event = kinhive_backend::domain::event_emitter::trust_event(
            format!("{granter}:{peer_id}"),
            TrustEvent::SpaceTrustGranted {
                granter_node_id: granter.clone(),
                grantee_node_id: peer_id.to_string(),
                space_id: space_id.to_string(),
                capabilities: caps,
            },
        );
        emit_strict(&self.state.ticket_store, &[event])
            .await
            .expect("emit outgoing trust event");
    }
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [FETCH-003]
///
/// A peer that holds *some* outgoing trust caps from us, but NOT
/// `can_announce_to` for the queried space, MUST NOT appear in the
/// announcement target list.
#[tokio::test]
async fn announce_excludes_peers_without_can_announce_to() {
    let t = TestDownloadState::new().await;

    // Peer A: full caps EXCEPT can_announce_to.
    t.grant_outgoing_trust(
        "peer-a",
        "space-1",
        kinhive_backend::domain::trust_reducer::TrustCaps {
            can_discover: true,
            can_sync_from: true,
            can_announce_to: false,
        },
    )
    .await;
    // Peer B: announce capability for a DIFFERENT space — must not leak to space-1.
    t.grant_outgoing_trust(
        "peer-b",
        "space-other",
        kinhive_backend::domain::trust_reducer::TrustCaps {
            can_discover: false,
            can_sync_from: false,
            can_announce_to: true,
        },
    )
    .await;

    let targets =
        kinhive_backend::protocol::content_announce::eligible_announce_targets(&t.state, "space-1")
            .await
            .expect("query eligible targets");
    assert!(
        targets.is_empty(),
        "no peer should be announced to for space-1; got {targets:?}"
    );
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [FETCH-003]
///
/// Only peers with an outgoing grant that includes `can_announce_to` for the
/// queried space appear in the target list. Other peers — even those with full
/// other capabilities — are filtered out.
#[tokio::test]
async fn announce_includes_only_peers_with_can_announce_to() {
    let t = TestDownloadState::new().await;

    // Eligible: peer-x has can_announce_to for space-1.
    t.grant_outgoing_trust(
        "peer-x",
        "space-1",
        kinhive_backend::domain::trust_reducer::TrustCaps {
            can_discover: true,
            can_sync_from: true,
            can_announce_to: true,
        },
    )
    .await;
    // Ineligible: peer-y has the announce bit for a *different* space.
    t.grant_outgoing_trust(
        "peer-y",
        "space-2",
        kinhive_backend::domain::trust_reducer::TrustCaps {
            can_discover: true,
            can_sync_from: true,
            can_announce_to: true,
        },
    )
    .await;
    // Ineligible: peer-z has space-1 trust without the announce bit.
    t.grant_outgoing_trust(
        "peer-z",
        "space-1",
        kinhive_backend::domain::trust_reducer::TrustCaps {
            can_discover: true,
            can_sync_from: true,
            can_announce_to: false,
        },
    )
    .await;

    let targets =
        kinhive_backend::protocol::content_announce::eligible_announce_targets(&t.state, "space-1")
            .await
            .expect("query eligible targets");
    assert_eq!(
        targets,
        vec!["peer-x".to_string()],
        "only peer-x should be in the announce target list for space-1; got {targets:?}"
    );
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [FETCH-003]
///
/// Inbound trust grants (where someone else granted *us* `can_announce_to`)
/// MUST NOT cause us to announce TO them. Only outgoing grants — grants whose
/// granter is `our_node_id` — count toward our announcement target list.
#[tokio::test]
async fn announce_ignores_inbound_grants() {
    let t = TestDownloadState::new().await;
    let other = "peer-other";
    let us = t.state.our_node_id.clone();

    // Other peer grants US can_announce_to. This is an INBOUND grant — it
    // describes their willingness to receive from us, not ours to send.
    let inbound_event = kinhive_backend::domain::event_emitter::trust_event(
        format!("{other}:{us}"),
        TrustEvent::SpaceTrustGranted {
            granter_node_id: other.to_string(),
            grantee_node_id: us.clone(),
            space_id: "space-1".to_string(),
            capabilities: kinhive_backend::domain::trust_reducer::TrustCaps {
                can_discover: true,
                can_sync_from: true,
                can_announce_to: true,
            },
        },
    );
    emit_strict(&t.state.ticket_store, &[inbound_event])
        .await
        .expect("emit inbound trust event");

    let targets =
        kinhive_backend::protocol::content_announce::eligible_announce_targets(&t.state, "space-1")
            .await
            .expect("query eligible targets");
    assert!(
        targets.is_empty(),
        "inbound grants must not become outbound announcement targets; got {targets:?}"
    );
}

/// Spec: specs/sync-reconciliation.md § "Multi-Source Download" [FETCH-003]
///
/// A wildcard `can_announce_to` grant is not membership: a peer holding only a
/// wildcard grant MUST NOT receive announcements for a Space it never joined,
/// while a peer holding a grant for that Space still does.
#[tokio::test]
async fn wildcard_announce_never_reaches_non_member() {
    let t = TestDownloadState::new().await;

    // Peer C: wildcard grant carrying can_announce_to, no grant for space-a.
    t.grant_outgoing_trust(
        "peer-c",
        kinhive_backend::domain::trust_reducer::WILDCARD_SPACE,
        kinhive_backend::domain::trust_reducer::TrustCaps {
            can_discover: true,
            can_sync_from: true,
            can_announce_to: true,
        },
    )
    .await;
    // Peer D: the same capabilities, granted for the announced Space.
    t.grant_outgoing_trust(
        "peer-d",
        "space-a",
        kinhive_backend::domain::trust_reducer::TrustCaps {
            can_discover: true,
            can_sync_from: true,
            can_announce_to: true,
        },
    )
    .await;

    let targets =
        kinhive_backend::protocol::content_announce::eligible_announce_targets(&t.state, "space-a")
            .await
            .expect("query eligible targets");
    assert_eq!(
        targets,
        vec!["peer-d".to_string()],
        "only the Space-granted peer should be announced to — a wildcard grant is not \
         membership; got {targets:?}"
    );
}
