//! Per-cycle authorization gate for the mirror sync loop.

use std::str::FromStr;
use std::time::Duration;

use crate::AppState;
use crate::ticket_policy::TicketStatus;

/// Check if this node still has valid authorization for a joined share.
///
/// Returns `true` if:
/// - This node owns the share (always authorized), OR
/// - There is at least one non-expired, Cedar-permitted entitlement granting
///   access to this share.
///
/// This is a lightweight defence-in-depth check run before each sync cycle to
/// catch denials between enforcement sweeps.  Results are cached for
/// `AUTH_CACHE_TTL` to avoid re-evaluating Cedar policies on every cycle.
pub(super) async fn is_share_still_authorized(
    state: &AppState,
    share_id: &str,
    cache: &mut Option<(tokio::time::Instant, bool)>,
) -> bool {
    const AUTH_CACHE_TTL: Duration = Duration::from_secs(30);

    if let Some((cached_at, result)) = cache
        && cached_at.elapsed() < AUTH_CACHE_TTL
    {
        return *result;
    }

    let result = evaluate_share_authorization(state, share_id).await;
    *cache = Some((tokio::time::Instant::now(), result));
    result
}

async fn evaluate_share_authorization(state: &AppState, share_id: &str) -> bool {
    // Owner's own shares always pass: if a watcher is running, this node owns the doc.
    if let Ok(doc_id) = crate::domain::space::SpaceId::from_str(share_id)
        && state.watchers.has_watcher(&doc_id).await
    {
        return true;
    }

    // Joiner side: if this node has actively joined this share, authorization is
    // delegated to the owner's enforcement loop (which denies sync at the protocol
    // level when entitlements expire). Local sync should continue.
    if let Ok(joined) = state.ticket_store.list_joined().await
        && joined.iter().any(|j| j.share_id == share_id)
    {
        return true;
    }

    // Owner side: check that at least one issued ticket for this share has a
    // non-expired, Cedar-allowed entitlement.
    let tickets = match state.ticket_store.list_projected_issued_tickets().await {
        Ok(t) => t,
        Err(_) => return true, // fail-open on query error
    };

    let now_ts = chrono::Utc::now().timestamp();
    for ticket in tickets.iter().filter(|t| t.share_id == share_id) {
        let entitlements = match state
            .ticket_store
            .projected_entitlements_for_ticket(&ticket.id)
            .await
        {
            Ok(e) => e,
            Err(_) => continue,
        };
        for ent in &entitlements {
            if ent.status != TicketStatus::Claimed {
                continue;
            }
            if let Some(ref cedar_policy) = ent.cedar_policy {
                let decision = state.policy_engine.evaluate_entitlement_validity(
                    &ent.entitlement_id,
                    share_id,
                    cedar_policy,
                    now_ts,
                );
                if decision.allowed {
                    return true;
                }
            } else {
                // No Cedar policy means unconditionally allowed.
                return true;
            }
        }
    }

    false
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicU64;

    use chrono::Utc;
    use iroh::Endpoint;
    use iroh::protocol::ProtocolHandler;
    use iroh_blobs::store::mem::MemStore;
    use iroh_docs::protocol::Docs;
    use iroh_gossip::net::Gossip;
    use tempfile::{TempDir, tempdir};

    use super::*;
    use crate::activity::ActivityStore;
    use crate::auth::AuthHook;
    use crate::config::AppConfig;
    use crate::domain::space::SpaceId;
    use crate::event_emitter::{emit, ticket_event};
    use crate::fs::WatcherManager;
    use crate::mirror_state::MirrorStateStore;
    use crate::store::ticket_store::{SqliteTicketStore, StoredJoinedTicket};
    use crate::sync::ReadSyncManager;
    use crate::ticket_policy::{TicketConstraint, TicketConstraints, TicketPolicyEngine};
    use crate::ticket_reducer::TicketEvent;

    struct TestAccessState {
        dir: TempDir,
        docs: Docs,
        state: Arc<AppState>,
    }

    impl TestAccessState {
        async fn new() -> anyhow::Result<Self> {
            let dir = tempdir()?;
            let path = dir.path();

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
            let ticket_store =
                Arc::new(SqliteTicketStore::load(path.join("tickets.sqlite3")).await?);
            let policy_engine = Arc::new(TicketPolicyEngine::new().map_err(anyhow::Error::msg)?);

            let blob_share_index = crate::blob_auth::BlobShareIndex::new();
            let watchers = WatcherManager::new(
                docs_api.clone(),
                mirror_state.clone(),
                blob_share_index.clone(),
            );
            let read_sync = Arc::new(ReadSyncManager::new());

            auth_hook.set_grant_store(ticket_store.clone());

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

            Ok(Self { dir, docs, state })
        }

        async fn cleanup(self) {
            self.state.watchers.stop_all().await;
            let _ = self.docs.shutdown().await;
            self.state.endpoint.close().await;
        }
    }

    fn share_id_from_byte(byte: u8) -> String {
        SpaceId::from_bytes([byte; 32]).to_string()
    }

    async fn emit_issued_entitlement(
        store: &SqliteTicketStore,
        ticket_id: &str,
        entitlement_id: &str,
        share_id: &str,
        created_at: String,
        constraints: TicketConstraints,
        max_uses: u64,
    ) {
        emit(
            store,
            &[
                ticket_event(
                    ticket_id,
                    TicketEvent::Issued {
                        ticket_id: ticket_id.to_string(),
                        share_id: share_id.to_string(),
                        mode: "Read".to_string(),
                        ticket: format!("ticket-str-{ticket_id}"),
                        created_at,
                        expires_at: None,
                        link_expires_at: None,
                        constraints,
                        cedar_policy: None,
                        entitlement_count: 1,
                        max_uses_per_entitlement: max_uses,
                    },
                ),
                ticket_event(
                    ticket_id,
                    TicketEvent::EntitlementCreated {
                        entitlement_id: entitlement_id.to_string(),
                        max_uses,
                        link_expires_at: None,
                    },
                ),
            ],
        )
        .await;
    }

    /// Baseline denial when store is empty, no watcher runs, and no share was joined.
    #[tokio::test]
    async fn returns_false_when_store_is_empty_and_no_watcher_or_join() -> anyhow::Result<()> {
        let test = TestAccessState::new().await?;
        let valid_hex = share_id_from_byte(0x11);

        let mut cache = None;
        assert!(!is_share_still_authorized(&test.state, &valid_hex, &mut cache).await);
        assert!(cache.is_some());

        let mut non_hex_cache = None;
        assert!(
            !is_share_still_authorized(&test.state, "not-a-valid-hex-share-id", &mut non_hex_cache)
                .await
        );
        assert!(non_hex_cache.is_some());

        test.cleanup().await;
        Ok(())
    }

    /// Running an owner watcher authorizes the share even with an empty ticket store.
    #[tokio::test]
    async fn owner_watcher_running_authorizes_without_tickets() -> anyhow::Result<()> {
        let test = TestAccessState::new().await?;
        let doc = test.state.docs.create().await?;
        let space_id = crate::doc_keys::space_id_from_namespace(doc.id());
        let share_id = space_id.to_string();
        let author = test.state.docs.author_default().await?;

        test.state
            .mirror_state
            .upsert_space_author(&share_id, &author.to_string())
            .await?;

        let root = test.dir.path().join("owned_share");
        tokio::fs::create_dir_all(&root).await?;
        let startup = test.state.watchers.start_watcher(space_id, root).await?;
        startup.wait_initial_scan(Duration::from_secs(5)).await?;

        let mut cache = None;
        assert!(is_share_still_authorized(&test.state, &share_id, &mut cache).await);

        test.cleanup().await;
        Ok(())
    }

    /// A joined share authorizes even when no issued tickets exist locally.
    #[tokio::test]
    async fn joined_share_authorizes_even_without_issued_tickets() -> anyhow::Result<()> {
        let test = TestAccessState::new().await?;
        let joined_share = share_id_from_byte(0x22);
        let other_share = share_id_from_byte(0x33);

        test.state
            .ticket_store
            .insert_joined(&StoredJoinedTicket {
                id: "joined-1".to_string(),
                share_id: joined_share.clone(),
                ticket: "iroh-ticket-1".to_string(),
                joined_at: Utc::now().to_rfc3339(),
                root_path: None,
                issued_ticket_id: None,
            })
            .await?;

        let mut cache = None;
        assert!(is_share_still_authorized(&test.state, &joined_share, &mut cache).await);

        let mut other_cache = None;
        assert!(!is_share_still_authorized(&test.state, &other_share, &mut other_cache).await);

        test.cleanup().await;
        Ok(())
    }

    /// A claimed entitlement with a valid Cedar policy authorizes, and a constraints update
    /// shrinking the window into the past flips authorization to denied.
    #[tokio::test]
    async fn claimed_entitlement_with_valid_cedar_policy_authorizes_and_constraints_update_expires()
    -> anyhow::Result<()> {
        let test = TestAccessState::new().await?;
        let share_id = share_id_from_byte(0x44);
        let created_at = (Utc::now() - chrono::Duration::seconds(120)).to_rfc3339();

        emit_issued_entitlement(
            &test.state.ticket_store,
            "ticket-valid",
            "ent-valid",
            &share_id,
            created_at,
            vec![
                TicketConstraint::MaxUses { max: 1 },
                TicketConstraint::ExpiresAfter {
                    duration_secs: 3600,
                },
            ],
            1,
        )
        .await;
        emit(
            &test.state.ticket_store,
            &[ticket_event(
                "ticket-valid",
                TicketEvent::EntitlementClaimed {
                    entitlement_id: "ent-valid".to_string(),
                    claimer_node_id: "peer-claimer".to_string(),
                },
            )],
        )
        .await;

        let mut cache = None;
        assert!(is_share_still_authorized(&test.state, &share_id, &mut cache).await);

        // Shrink the expiry window below the 120s age of the ticket.
        emit(
            &test.state.ticket_store,
            &[ticket_event(
                "ticket-valid",
                TicketEvent::ConstraintsUpdated {
                    new_max_uses: None,
                    constraints: Some(vec![
                        TicketConstraint::MaxUses { max: 1 },
                        TicketConstraint::ExpiresAfter { duration_secs: 60 },
                    ]),
                },
            )],
        )
        .await;

        let mut fresh_cache = None;
        assert!(!is_share_still_authorized(&test.state, &share_id, &mut fresh_cache).await);

        test.cleanup().await;
        Ok(())
    }

    /// An expired Cedar policy denies even if the projected entitlement status is still Claimed.
    #[tokio::test]
    async fn expired_cedar_policy_denies_even_while_entitlement_status_is_claimed()
    -> anyhow::Result<()> {
        let test = TestAccessState::new().await?;
        let share_id = share_id_from_byte(0x55);
        let created_at = (Utc::now() - chrono::Duration::seconds(120)).to_rfc3339();

        emit_issued_entitlement(
            &test.state.ticket_store,
            "ticket-expired-cedar",
            "ent-expired-cedar",
            &share_id,
            created_at,
            vec![
                TicketConstraint::MaxUses { max: 1 },
                TicketConstraint::ExpiresAfter { duration_secs: 60 },
            ],
            1,
        )
        .await;
        emit(
            &test.state.ticket_store,
            &[ticket_event(
                "ticket-expired-cedar",
                TicketEvent::EntitlementClaimed {
                    entitlement_id: "ent-expired-cedar".to_string(),
                    claimer_node_id: "peer-claimer".to_string(),
                },
            )],
        )
        .await;

        let entitlements = test
            .state
            .ticket_store
            .projected_entitlements_for_ticket("ticket-expired-cedar")
            .await?;
        assert_eq!(entitlements.len(), 1);
        assert_eq!(entitlements[0].status, TicketStatus::Claimed);

        let mut cache = None;
        assert!(!is_share_still_authorized(&test.state, &share_id, &mut cache).await);

        test.cleanup().await;
        Ok(())
    }

    /// Pending, partially-claimed, revoked, expired, and other-share entitlements do not
    /// authorize, while one revoked + one valid claimed entitlement for the same share authorizes.
    #[tokio::test]
    async fn non_claimed_or_revoked_entitlements_deny_unless_another_valid_claimed_exists()
    -> anyhow::Result<()> {
        let test = TestAccessState::new().await?;
        let share_id = share_id_from_byte(0x66);
        let other_share_id = share_id_from_byte(0x77);
        let now_str = Utc::now().to_rfc3339();

        // 1. Unclaimed Pending entitlement.
        emit_issued_entitlement(
            &test.state.ticket_store,
            "ticket-pending",
            "ent-pending",
            &share_id,
            now_str.clone(),
            vec![TicketConstraint::MaxUses { max: 1 }],
            1,
        )
        .await;

        // 2. Partially-claimed Pending entitlement (max_uses: 2, 1 claim).
        emit_issued_entitlement(
            &test.state.ticket_store,
            "ticket-partial",
            "ent-partial",
            &share_id,
            now_str.clone(),
            vec![TicketConstraint::MaxUses { max: 2 }],
            2,
        )
        .await;
        emit(
            &test.state.ticket_store,
            &[ticket_event(
                "ticket-partial",
                TicketEvent::EntitlementClaimed {
                    entitlement_id: "ent-partial".to_string(),
                    claimer_node_id: "peer-partial".to_string(),
                },
            )],
        )
        .await;

        // 3. Revoked entitlement.
        emit_issued_entitlement(
            &test.state.ticket_store,
            "ticket-revoked",
            "ent-revoked",
            &share_id,
            now_str.clone(),
            vec![TicketConstraint::MaxUses { max: 1 }],
            1,
        )
        .await;
        emit(
            &test.state.ticket_store,
            &[
                ticket_event(
                    "ticket-revoked",
                    TicketEvent::EntitlementClaimed {
                        entitlement_id: "ent-revoked".to_string(),
                        claimer_node_id: "peer-revoked".to_string(),
                    },
                ),
                ticket_event(
                    "ticket-revoked",
                    TicketEvent::EntitlementRevoked {
                        entitlement_id: "ent-revoked".to_string(),
                    },
                ),
            ],
        )
        .await;

        // 4. Expired entitlement.
        emit_issued_entitlement(
            &test.state.ticket_store,
            "ticket-expired",
            "ent-expired",
            &share_id,
            now_str.clone(),
            vec![TicketConstraint::MaxUses { max: 1 }],
            1,
        )
        .await;
        emit(
            &test.state.ticket_store,
            &[
                ticket_event(
                    "ticket-expired",
                    TicketEvent::EntitlementClaimed {
                        entitlement_id: "ent-expired".to_string(),
                        claimer_node_id: "peer-expired".to_string(),
                    },
                ),
                ticket_event(
                    "ticket-expired",
                    TicketEvent::EntitlementExpired {
                        entitlement_id: "ent-expired".to_string(),
                    },
                ),
            ],
        )
        .await;

        // 5. Valid Claimed entitlement on a DIFFERENT share.
        emit_issued_entitlement(
            &test.state.ticket_store,
            "ticket-other-share",
            "ent-other-share",
            &other_share_id,
            now_str.clone(),
            vec![TicketConstraint::MaxUses { max: 1 }],
            1,
        )
        .await;
        emit(
            &test.state.ticket_store,
            &[ticket_event(
                "ticket-other-share",
                TicketEvent::EntitlementClaimed {
                    entitlement_id: "ent-other-share".to_string(),
                    claimer_node_id: "peer-other".to_string(),
                },
            )],
        )
        .await;

        let mut cache = None;
        assert!(!is_share_still_authorized(&test.state, &share_id, &mut cache).await);

        // Now add one valid Claimed entitlement on `share_id` alongside the revoked one.
        emit_issued_entitlement(
            &test.state.ticket_store,
            "ticket-good",
            "ent-good",
            &share_id,
            now_str,
            vec![TicketConstraint::MaxUses { max: 1 }],
            1,
        )
        .await;
        emit(
            &test.state.ticket_store,
            &[ticket_event(
                "ticket-good",
                TicketEvent::EntitlementClaimed {
                    entitlement_id: "ent-good".to_string(),
                    claimer_node_id: "peer-good".to_string(),
                },
            )],
        )
        .await;

        let mut fresh_cache = None;
        assert!(is_share_still_authorized(&test.state, &share_id, &mut fresh_cache).await);

        test.cleanup().await;
        Ok(())
    }

    /// Positive cache entry stays valid for < 30s and re-evaluates at the exact 30s boundary.
    #[tokio::test]
    async fn cache_hit_within_ttl_preserves_positive_result_and_expires_at_30s_boundary()
    -> anyhow::Result<()> {
        let test = TestAccessState::new().await?;
        let share_id = share_id_from_byte(0x88);

        emit_issued_entitlement(
            &test.state.ticket_store,
            "ticket-ttl-pos",
            "ent-ttl-pos",
            &share_id,
            Utc::now().to_rfc3339(),
            vec![TicketConstraint::MaxUses { max: 1 }],
            1,
        )
        .await;
        emit(
            &test.state.ticket_store,
            &[ticket_event(
                "ticket-ttl-pos",
                TicketEvent::EntitlementClaimed {
                    entitlement_id: "ent-ttl-pos".to_string(),
                    claimer_node_id: "peer-pos".to_string(),
                },
            )],
        )
        .await;

        tokio::time::pause();

        let mut cache = None;
        assert!(is_share_still_authorized(&test.state, &share_id, &mut cache).await);
        assert!(cache.is_some());

        // Revoke underlying entitlement while cached.
        emit(
            &test.state.ticket_store,
            &[ticket_event(
                "ticket-ttl-pos",
                TicketEvent::EntitlementRevoked {
                    entitlement_id: "ent-ttl-pos".to_string(),
                },
            )],
        )
        .await;

        tokio::time::advance(Duration::from_secs(29)).await;
        assert!(
            is_share_still_authorized(&test.state, &share_id, &mut cache).await,
            "positive result must remain cached before 30s TTL elapses"
        );

        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(
            !is_share_still_authorized(&test.state, &share_id, &mut cache).await,
            "cache must expire at 30s and observe the revocation"
        );

        tokio::time::resume();
        test.cleanup().await;
        Ok(())
    }

    /// Negative cache entry stays valid for < 30s and re-evaluates at the exact 30s boundary.
    #[tokio::test]
    async fn cache_hit_within_ttl_preserves_negative_result_until_ttl_expires() -> anyhow::Result<()>
    {
        let test = TestAccessState::new().await?;
        let share_id = share_id_from_byte(0x99);

        tokio::time::pause();

        let mut cache = None;
        assert!(!is_share_still_authorized(&test.state, &share_id, &mut cache).await);
        assert!(cache.is_some());

        // Authorize the share via join record while negative entry is cached.
        test.state
            .ticket_store
            .insert_joined(&StoredJoinedTicket {
                id: "joined-ttl".to_string(),
                share_id: share_id.clone(),
                ticket: "iroh-ticket-ttl".to_string(),
                joined_at: Utc::now().to_rfc3339(),
                root_path: None,
                issued_ticket_id: None,
            })
            .await?;

        tokio::time::advance(Duration::from_secs(29)).await;
        assert!(
            !is_share_still_authorized(&test.state, &share_id, &mut cache).await,
            "negative result must remain cached before 30s TTL elapses"
        );

        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(
            is_share_still_authorized(&test.state, &share_id, &mut cache).await,
            "cache must expire at 30s and observe the new join record"
        );

        tokio::time::resume();
        test.cleanup().await;
        Ok(())
    }

    /// Query error from `list_projected_issued_tickets` (missing `events` table) fails open and
    /// caches the positive result.
    #[tokio::test]
    async fn fail_open_on_dropped_events_table_and_caches_result() -> anyhow::Result<()> {
        let test = TestAccessState::new().await?;
        let share_id = share_id_from_byte(0xaa);

        {
            let conn = test.state.ticket_store.connection().await;
            conn.execute("DROP TABLE events", [])?;
        }

        tokio::time::pause();

        let mut cache = None;
        assert!(is_share_still_authorized(&test.state, &share_id, &mut cache).await);
        assert!(cache.is_some());

        tokio::time::advance(Duration::from_secs(29)).await;
        assert!(is_share_still_authorized(&test.state, &share_id, &mut cache).await);

        tokio::time::resume();
        test.cleanup().await;
        Ok(())
    }

    /// Corrupt ticket event JSON in `events` causes `list_projected_issued_tickets` to error,
    /// triggering fail-open authorization.
    #[tokio::test]
    async fn fail_open_on_malformed_ticket_event_json_in_events_table() -> anyhow::Result<()> {
        let test = TestAccessState::new().await?;
        let share_id = share_id_from_byte(0xbb);

        {
            let conn = test.state.ticket_store.connection().await;
            conn.execute(
                "INSERT INTO events (stream_id, event_type, payload, metadata, sequence)
                 VALUES (?1, ?2, ?3, NULL, 1)",
                rusqlite::params!["ticket:corrupt", "Issued", "{not valid json"],
            )?;
        }

        let mut cache = None;
        assert!(is_share_still_authorized(&test.state, &share_id, &mut cache).await);
        assert!(cache.is_some());

        test.cleanup().await;
        Ok(())
    }

    /// Cedar policy parse or entity UID construction errors deny access rather than failing open.
    #[tokio::test]
    async fn cedar_policy_parse_error_or_invalid_entity_denies_without_fail_open()
    -> anyhow::Result<()> {
        let test = TestAccessState::new().await?;
        let now_str = Utc::now().to_rfc3339();

        // Case 1: `"` in share_id breaks Cedar entity literal parsing in generated policy.
        let bad_share_id = "share-\"bad";
        emit_issued_entitlement(
            &test.state.ticket_store,
            "ticket-bad-share",
            "ent-ok",
            bad_share_id,
            now_str.clone(),
            vec![TicketConstraint::MaxUses { max: 1 }],
            1,
        )
        .await;
        emit(
            &test.state.ticket_store,
            &[ticket_event(
                "ticket-bad-share",
                TicketEvent::EntitlementClaimed {
                    entitlement_id: "ent-ok".to_string(),
                    claimer_node_id: "peer-bad-share".to_string(),
                },
            )],
        )
        .await;

        let mut cache1 = None;
        assert!(!is_share_still_authorized(&test.state, bad_share_id, &mut cache1).await);

        // Case 2: `"` in entitlement_id breaks Cedar policy / entity UID evaluation.
        let good_share_id = share_id_from_byte(0xcc);
        emit_issued_entitlement(
            &test.state.ticket_store,
            "ticket-bad-ent",
            "ent-\"bad",
            &good_share_id,
            now_str,
            vec![TicketConstraint::MaxUses { max: 1 }],
            1,
        )
        .await;
        emit(
            &test.state.ticket_store,
            &[ticket_event(
                "ticket-bad-ent",
                TicketEvent::EntitlementClaimed {
                    entitlement_id: "ent-\"bad".to_string(),
                    claimer_node_id: "peer-bad-ent".to_string(),
                },
            )],
        )
        .await;

        let mut cache2 = None;
        assert!(!is_share_still_authorized(&test.state, &good_share_id, &mut cache2).await);

        test.cleanup().await;
        Ok(())
    }
}
