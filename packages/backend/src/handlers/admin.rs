//! Admin-only endpoints.

use std::sync::Arc;

use axum::{Json, extract::State};

use crate::AppState;
use crate::error::AppError;
use crate::services::compaction;
use crate::services::invite_retention;
use crate::store::event_store::{CompactionStats, InvitePruneStats};

/// Trigger an immediate expired-invite-link prune pass.
#[utoipa::path(
    post,
    path = "/api/admin/prune-invites",
    responses(
        (status = 200, description = "Invite prune stats", body = InvitePruneStats),
        (status = 500, description = "Prune failed", body = crate::api_types::ErrorResponse)
    )
)]
pub async fn prune_invites_now(
    State(state): State<Arc<AppState>>,
) -> Result<Json<InvitePruneStats>, AppError> {
    let stats = invite_retention::prune_expired_pending_links(
        &state.ticket_store,
        state.config.invite_link_retention_days,
    )
    .await?;
    Ok(Json(stats))
}

/// Trigger an immediate event-stream compaction pass.
#[utoipa::path(
    post,
    path = "/api/admin/compact",
    responses(
        (status = 200, description = "Compaction stats", body = CompactionStats),
        (status = 500, description = "Compaction failed", body = crate::api_types::ErrorResponse)
    )
)]
pub async fn compact_now(
    State(state): State<Arc<AppState>>,
) -> Result<Json<CompactionStats>, AppError> {
    let stats = compaction::run_compaction(
        &state.ticket_store,
        state.config.event_stream_retention_days,
    )
    .await?;
    Ok(Json(stats))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::AtomicU64;

    use axum::Router;
    use axum::body::Body;
    use chrono::Utc;
    use http::{Method, Request, StatusCode, header};
    use http_body_util::BodyExt;
    use iroh::Endpoint;
    use iroh::protocol::ProtocolHandler;
    use iroh_blobs::store::mem::MemStore;
    use iroh_docs::protocol::Docs;
    use iroh_gossip::net::Gossip;
    use tempfile::{TempDir, tempdir};
    use tower::ServiceExt;

    use super::*;
    use crate::activity::ActivityStore;
    use crate::admin_token;
    use crate::auth::AuthHook;
    use crate::config::AppConfig;
    use crate::event_emitter::{emit, ticket_event};
    use crate::mirror_state::MirrorStateStore;
    use crate::routes;
    use crate::store::event_store::{EventRecord, Snapshot};
    use crate::store::ticket_store::{SqliteTicketStore, StoredJoinedTicket};
    use crate::sync::ReadSyncManager;
    use crate::ticket_policy::{TicketPolicyEngine, default_constraints};
    use crate::ticket_reducer::TicketEvent;

    const TEST_ADMIN_TOKEN: &str = "test-admin-token";

    struct TestApp {
        _dir: TempDir,
        docs: Docs,
        db_path: PathBuf,
        state: Arc<AppState>,
        router: Router,
    }

    impl TestApp {
        async fn new() -> anyhow::Result<Self> {
            let dir = tempdir()?;
            let path = dir.path();
            let db_path = path.join("tickets.sqlite3");

            let auth_hook = AuthHook::new();
            let endpoint = Endpoint::builder(iroh::endpoint::presets::N0)
                .relay_mode(iroh::RelayMode::Disabled)
                .hooks(auth_hook.clone())
                .bind()
                .await?;

            let blobs: iroh_blobs::api::Store = MemStore::new().into();
            let gossip = Gossip::builder().spawn(endpoint.clone());
            let docs = Docs::memory()
                .spawn(endpoint.clone(), blobs.clone(), gossip)
                .await?;
            let docs_api = Arc::new(docs.api().clone());

            let mirror_state =
                Arc::new(MirrorStateStore::load(path.join("mirror_state.sqlite3")).await?);
            let ticket_store = Arc::new(SqliteTicketStore::load(db_path.clone()).await?);
            let policy_engine = Arc::new(TicketPolicyEngine::new().map_err(anyhow::Error::msg)?);

            let blob_share_index = crate::blob_auth::BlobShareIndex::new();
            let watchers = crate::fs::WatcherManager::new(
                docs_api.clone(),
                mirror_state.clone(),
                blob_share_index.clone(),
            );
            let read_sync = Arc::new(ReadSyncManager::new());

            let config = AppConfig::default();
            let content_fetcher =
                crate::sync::multi_source_download::ContentFetcher::new(&endpoint, &config);

            let state = Arc::new(AppState {
                our_node_id: endpoint.id().to_string(),
                endpoint,
                docs: docs_api,
                blobs,
                watchers,
                auth: auth_hook,
                mirror_state,
                read_sync,
                ticket_store,
                policy_engine,
                activity_store: Arc::new(tokio::sync::Mutex::new(ActivityStore::new(200))),
                diagnostics_client_events: crate::store::diagnostics::DiagnosticsClientEvents::new(
                    100,
                ),
                ticket_seq: Arc::new(AtomicU64::new(1)),
                content_providers:
                    crate::store::content_provider_registry::ContentProviderRegistry::new(),
                download_stats: crate::store::content_provider_registry::DownloadStatsTracker::new(
                ),
                content_fetcher,
                blob_share_index,
                data_dir: path.to_path_buf(),
                retry_ledger: crate::sync::PeerRetryLedger::new(config.provider_failure_threshold),
                blob_demotions: crate::sync::BlobDemotionSet::new(),
                expiry_notify: Arc::new(tokio::sync::Notify::new()),
                compaction_tracker: Arc::new(crate::services::compaction::IdleTracker::new()),
                config,
            });

            let router = admin_token::admin_auth_layer(
                routes::build_router(state.clone()),
                Arc::from(TEST_ADMIN_TOKEN),
            );

            Ok(Self {
                _dir: dir,
                docs,
                db_path,
                state,
                router,
            })
        }

        async fn send(&self, request: Request<Body>) -> anyhow::Result<axum::response::Response> {
            Ok(self.router.clone().oneshot(request).await?)
        }

        async fn cleanup(self) {
            let _ = self.docs.shutdown().await;
            self.state.endpoint.close().await;
        }
    }

    fn authed_request(method: Method, uri: &str) -> anyhow::Result<Request<Body>> {
        Ok(Request::builder()
            .method(method)
            .uri(uri)
            .header(header::AUTHORIZATION, format!("Bearer {TEST_ADMIN_TOKEN}"))
            .body(Body::empty())?)
    }

    async fn read_json(response: axum::response::Response) -> anyhow::Result<serde_json::Value> {
        let bytes = response.into_body().collect().await?.to_bytes();
        Ok(serde_json::from_slice(&bytes)?)
    }

    async fn append_n_events(
        store: &SqliteTicketStore,
        stream_id: &str,
        count: usize,
    ) -> anyhow::Result<()> {
        let events: Vec<EventRecord> = (0..count)
            .map(|i| EventRecord {
                stream_id: stream_id.to_string(),
                event_type: "Test".to_string(),
                payload: i.to_string(),
                metadata: None,
            })
            .collect();
        store.append_events(&events).await?;
        Ok(())
    }

    async fn seed_lapsed_ticket(
        store: &SqliteTicketStore,
        ticket_id: &str,
        share_id: &str,
        lapsed_days: i64,
    ) -> String {
        let created = Utc::now() - chrono::Duration::days(lapsed_days);
        let created_at = created.to_rfc3339();
        let link_expires_at = (created + chrono::Duration::hours(1)).to_rfc3339();
        let entitlement_id = format!("ent-{ticket_id}");

        emit(
            store,
            &[
                ticket_event(
                    ticket_id,
                    TicketEvent::Issued {
                        ticket_id: ticket_id.to_string(),
                        share_id: share_id.to_string(),
                        mode: "Read".to_string(),
                        ticket: format!("iroh-ticket-{ticket_id}"),
                        created_at,
                        expires_at: None,
                        link_expires_at: Some(link_expires_at),
                        constraints: default_constraints(),
                        cedar_policy: None,
                        entitlement_count: 1,
                        max_uses_per_entitlement: 1,
                    },
                ),
                ticket_event(
                    ticket_id,
                    TicketEvent::EntitlementCreated {
                        entitlement_id: entitlement_id.clone(),
                        max_uses: 1,
                        link_expires_at: None,
                    },
                ),
            ],
        )
        .await;

        entitlement_id
    }

    #[tokio::test]
    async fn admin_routes_reject_missing_wrong_and_non_bearer_tokens() -> anyhow::Result<()> {
        let app = TestApp::new().await?;

        for uri in ["/api/admin/compact", "/api/admin/prune-invites"] {
            let unauthed = app
                .send(
                    Request::builder()
                        .method(Method::POST)
                        .uri(uri)
                        .body(Body::empty())?,
                )
                .await?;
            assert_eq!(unauthed.status(), StatusCode::UNAUTHORIZED);
            assert_eq!(
                unauthed
                    .headers()
                    .get(header::WWW_AUTHENTICATE)
                    .and_then(|v| v.to_str().ok()),
                Some("Bearer realm=\"kinhive\"")
            );
            let body = read_json(unauthed).await?;
            assert_eq!(body, serde_json::json!({ "error": "unauthorized" }));

            for auth_header in [
                "Bearer wrong-token",
                "Basic dXNlcjpwYXNz",
                "Bearer",
                "Bearer   ",
            ] {
                let resp = app
                    .send(
                        Request::builder()
                            .method(Method::POST)
                            .uri(uri)
                            .header(header::AUTHORIZATION, auth_header)
                            .body(Body::empty())?,
                    )
                    .await?;
                assert_eq!(
                    resp.status(),
                    StatusCode::UNAUTHORIZED,
                    "header {auth_header:?} on {uri} must return 401"
                );
                assert_eq!(
                    resp.headers()
                        .get(header::WWW_AUTHENTICATE)
                        .and_then(|v| v.to_str().ok()),
                    Some("Bearer realm=\"kinhive\"")
                );
                let body = read_json(resp).await?;
                assert_eq!(body, serde_json::json!({ "error": "unauthorized" }));
            }
        }

        app.cleanup().await;
        Ok(())
    }

    #[tokio::test]
    async fn admin_routes_reject_get_method_with_405_when_authorized() -> anyhow::Result<()> {
        let app = TestApp::new().await?;

        for uri in ["/api/admin/compact", "/api/admin/prune-invites"] {
            let resp = app.send(authed_request(Method::GET, uri)?).await?;
            assert_eq!(resp.status(), StatusCode::METHOD_NOT_ALLOWED);
        }

        app.cleanup().await;
        Ok(())
    }

    #[tokio::test]
    async fn compact_now_empty_store_returns_zero_stats() -> anyhow::Result<()> {
        let app = TestApp::new().await?;

        let resp = app
            .send(authed_request(Method::POST, "/api/admin/compact")?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let stats: CompactionStats = serde_json::from_value(read_json(resp).await?)?;
        assert_eq!(stats.streams_compacted, 0);
        assert_eq!(stats.streams_folded, 0);
        assert_eq!(stats.events_deleted, 0);

        app.cleanup().await;
        Ok(())
    }

    #[tokio::test]
    async fn compact_now_compacts_old_terminal_streams_and_preserves_recent_and_active_ones()
    -> anyhow::Result<()> {
        let app = TestApp::new().await?;

        append_n_events(&app.state.ticket_store, "ticket:old-revoked", 5).await?;
        app.state
            .ticket_store
            .save_snapshot(&Snapshot {
                stream_id: "ticket:old-revoked".to_string(),
                state: "\"Revoked\"".to_string(),
                last_sequence: 3,
                created_at: String::new(),
            })
            .await?;

        append_n_events(&app.state.ticket_store, "ticket:recent-revoked", 4).await?;
        app.state
            .ticket_store
            .save_snapshot(&Snapshot {
                stream_id: "ticket:recent-revoked".to_string(),
                state: "\"Revoked\"".to_string(),
                last_sequence: 2,
                created_at: String::new(),
            })
            .await?;

        append_n_events(&app.state.ticket_store, "ticket:active-pending", 4).await?;
        app.state
            .ticket_store
            .save_snapshot(&Snapshot {
                stream_id: "ticket:active-pending".to_string(),
                state: "{\"Pending\":{\"use_count\":0,\"max_uses\":1,\"entitlement_count\":0}}"
                    .to_string(),
                last_sequence: 2,
                created_at: String::new(),
            })
            .await?;

        // Backdate old-revoked and active-pending beyond the 90-day default retention window.
        let old_ts = (Utc::now() - chrono::Duration::days(120))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        {
            let conn = rusqlite::Connection::open(&app.db_path)?;
            conn.execute(
                "UPDATE events SET created_at = ?1 WHERE stream_id IN ('ticket:old-revoked', 'ticket:active-pending')",
                rusqlite::params![old_ts],
            )?;
        }

        let resp = app
            .send(authed_request(Method::POST, "/api/admin/compact")?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let stats: CompactionStats = serde_json::from_value(read_json(resp).await?)?;
        assert_eq!(stats.streams_compacted, 1);
        assert_eq!(stats.streams_folded, 0);
        assert_eq!(stats.events_deleted, 3);

        let old_surviving = app
            .state
            .ticket_store
            .load_stream("ticket:old-revoked", None)
            .await?;
        assert_eq!(old_surviving.len(), 2);
        assert_eq!(old_surviving[0].sequence, 4);
        assert_eq!(old_surviving[1].sequence, 5);

        assert_eq!(
            app.state
                .ticket_store
                .load_stream("ticket:recent-revoked", None)
                .await?
                .len(),
            4
        );
        assert_eq!(
            app.state
                .ticket_store
                .load_stream("ticket:active-pending", None)
                .await?
                .len(),
            4
        );

        // Second call is idempotent.
        let repeat = app
            .send(authed_request(Method::POST, "/api/admin/compact")?)
            .await?;
        assert_eq!(repeat.status(), StatusCode::OK);
        let repeat_stats: CompactionStats = serde_json::from_value(read_json(repeat).await?)?;
        assert_eq!(repeat_stats.streams_compacted, 0);
        assert_eq!(repeat_stats.streams_folded, 0);
        assert_eq!(repeat_stats.events_deleted, 0);

        app.cleanup().await;
        Ok(())
    }

    #[tokio::test]
    async fn prune_invites_now_prunes_only_expired_unredeemed_links_past_retention()
    -> anyhow::Result<()> {
        let app = TestApp::new().await?;

        seed_lapsed_ticket(&app.state.ticket_store, "ticket-expired-old", "share-1", 45).await;
        seed_lapsed_ticket(
            &app.state.ticket_store,
            "ticket-expired-recent",
            "share-2",
            5,
        )
        .await;

        let claimed_ent =
            seed_lapsed_ticket(&app.state.ticket_store, "ticket-claimed", "share-3", 45).await;
        emit(
            &app.state.ticket_store,
            &[ticket_event(
                "ticket-claimed",
                TicketEvent::EntitlementClaimed {
                    entitlement_id: claimed_ent,
                    claimer_node_id: "peer-claimer".to_string(),
                },
            )],
        )
        .await;

        seed_lapsed_ticket(&app.state.ticket_store, "ticket-joined", "share-4", 45).await;
        app.state
            .ticket_store
            .insert_joined(&StoredJoinedTicket {
                id: "joined-ref".to_string(),
                share_id: "share-4".to_string(),
                ticket: "iroh-ticket-joined".to_string(),
                joined_at: Utc::now().to_rfc3339(),
                root_path: None,
                issued_ticket_id: Some("ticket-joined".to_string()),
            })
            .await?;

        let resp = app
            .send(authed_request(Method::POST, "/api/admin/prune-invites")?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let stats: InvitePruneStats = serde_json::from_value(read_json(resp).await?)?;
        assert_eq!(
            stats,
            InvitePruneStats {
                tickets_pruned: 1,
                events_deleted: 2,
            }
        );

        let surviving: Vec<String> = app
            .state
            .ticket_store
            .list_projected_issued_tickets()
            .await?
            .into_iter()
            .map(|t| t.id)
            .collect();
        assert!(!surviving.contains(&"ticket-expired-old".to_string()));
        assert!(surviving.contains(&"ticket-expired-recent".to_string()));
        assert!(surviving.contains(&"ticket-claimed".to_string()));
        assert!(surviving.contains(&"ticket-joined".to_string()));

        // Second call is idempotent.
        let repeat = app
            .send(authed_request(Method::POST, "/api/admin/prune-invites")?)
            .await?;
        assert_eq!(repeat.status(), StatusCode::OK);
        let repeat_stats: InvitePruneStats = serde_json::from_value(read_json(repeat).await?)?;
        assert_eq!(repeat_stats, InvitePruneStats::default());

        app.cleanup().await;
        Ok(())
    }

    #[tokio::test]
    async fn admin_routes_propagate_store_errors_as_500_error_response() -> anyhow::Result<()> {
        let app = TestApp::new().await?;

        {
            let conn = rusqlite::Connection::open(&app.db_path)?;
            conn.execute("DROP TABLE snapshots", [])?;
            conn.execute("DROP TABLE events", [])?;
        }

        let compact_resp = app
            .send(authed_request(Method::POST, "/api/admin/compact")?)
            .await?;
        assert_eq!(compact_resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let compact_body = read_json(compact_resp).await?;
        assert!(
            compact_body["error"]
                .as_str()
                .is_some_and(|s| !s.is_empty()),
            "expected non-empty JSON error message for compact failure: {compact_body}"
        );

        let prune_resp = app
            .send(authed_request(Method::POST, "/api/admin/prune-invites")?)
            .await?;
        assert_eq!(prune_resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let prune_body = read_json(prune_resp).await?;
        assert!(
            prune_body["error"].as_str().is_some_and(|s| !s.is_empty()),
            "expected non-empty JSON error message for prune-invites failure: {prune_body}"
        );

        app.cleanup().await;
        Ok(())
    }
}
