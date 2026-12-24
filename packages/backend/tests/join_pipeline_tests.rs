//! Unit-style tests for join_pipeline steps.
//!
//! Uses a lightweight `TestPipelineState` helper that builds a minimal AppState
//! with real SQLite stores + Iroh endpoint (no network), allowing isolated testing
//! of store-based pipeline steps (1, 2, 5, 7, 8).

use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use tempfile::{TempDir, tempdir};

use kinhive_backend::auth::AuthHook;
use kinhive_backend::event_emitter::{emit_strict, ticket_event};
use kinhive_backend::handlers::join_pipeline::{
    ValidatedLocalTicket, consume_local_ticket, finalize_join, validate_entitlement,
    validate_local_ticket,
};
use kinhive_backend::handlers::peer_api::ShareCapability;
use kinhive_backend::mirror_state::MirrorStateStore;
use kinhive_backend::ticket_policy::{
    TicketConstraint, TicketPolicyEngine, TicketStatus, default_constraints,
};
use kinhive_backend::ticket_reducer::TicketEvent;
use kinhive_backend::ticket_store::{SqliteTicketStore, StoredIssuedTicket};
use kinhive_backend::{AppState, activity::ActivityStore};

// ── Test Infrastructure ──────────────────────────────────────────────────────

/// Lightweight AppState for testing pipeline steps that don't require networking.
/// Uses real SQLite stores in a temp dir + a minimal Iroh endpoint (relay disabled).
struct TestPipelineState {
    pub state: Arc<AppState>,
    _data_dir: TempDir,
}

impl TestPipelineState {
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

        let content_fetcher = kinhive_backend::sync::multi_source_download::ContentFetcher::new(
            &endpoint,
            &kinhive_backend::config::AppConfig::default(),
        );
        let space_v2 = kinhive_backend::services::space_v2::SpaceV2Service::load(
            ticket_store.clone(),
            data_dir.path(),
            false,
        )
        .await
        .unwrap();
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
            diagnostics_client_events:
                kinhive_backend::store::diagnostics::DiagnosticsClientEvents::new(100),
            ticket_seq: Arc::new(AtomicU64::new(1)),
            content_providers:
                kinhive_backend::store::content_provider_registry::ContentProviderRegistry::new(),
            download_stats:
                kinhive_backend::store::content_provider_registry::DownloadStatsTracker::new(),
            content_fetcher,
            blob_share_index,
            data_dir: data_dir.path().to_path_buf(),
            retry_ledger: kinhive_backend::sync::PeerRetryLedger::new(
                kinhive_backend::config::AppConfig::default().provider_failure_threshold,
            ),
            blob_demotions: kinhive_backend::sync::BlobDemotionSet::new(),
            expiry_notify: Arc::new(tokio::sync::Notify::new()),
            compaction_tracker: Arc::new(kinhive_backend::services::compaction::IdleTracker::new()),
            blob_reclaim: Arc::new(kinhive_backend::services::blob_reclaim::BlobReclaim::new()),
            deny_snapshot: Arc::new(
                kinhive_backend::store::deny_snapshot::DenySnapshot::loaded_empty(),
            ),
            grant_locks: kinhive_backend::services::window_service::GrantLocks::default(),
            space_issuing: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            space_shadow: kinhive_backend::space_shadow::SpaceShadow::start().0,
            space_v2,
        });

        Self {
            state,
            _data_dir: data_dir,
        }
    }

    /// Insert a sample issued ticket into the store.
    async fn insert_issued(&self, ticket: &StoredIssuedTicket) {
        let max_uses_per_entitlement = ticket
            .constraints
            .iter()
            .find_map(|constraint| match constraint {
                TicketConstraint::MaxUses { max } => Some(*max),
                #[allow(unreachable_patterns)]
                _ => None,
            })
            .unwrap_or(1);

        let mut events = vec![ticket_event(
            &ticket.id,
            TicketEvent::Issued {
                ticket_id: ticket.id.clone(),
                share_id: ticket.share_id.clone(),
                mode: ticket.mode.clone(),
                ticket: ticket.ticket.clone(),
                created_at: ticket.created_at.clone(),
                expires_at: ticket.expires_at.clone(),
                constraints: ticket.constraints.clone(),
                cedar_policy: ticket.cedar_policy.clone(),
                entitlement_count: 1,
                max_uses_per_entitlement,
                link_expires_at: None,
            },
        )];

        if ticket.status == TicketStatus::Revoked {
            events.push(ticket_event(&ticket.id, TicketEvent::Revoked));
        } else if ticket.status == TicketStatus::Expired {
            events.push(ticket_event(&ticket.id, TicketEvent::Expired));
        }

        emit_strict(&self.state.ticket_store, &events)
            .await
            .expect("seed issued ticket");
    }
}

fn sample_issued(id: &str, ticket_str: &str) -> StoredIssuedTicket {
    sample_issued_with_constraints(id, ticket_str, default_constraints())
}

fn sample_issued_with_constraints(
    id: &str,
    ticket_str: &str,
    constraints: Vec<TicketConstraint>,
) -> StoredIssuedTicket {
    let created_at = chrono::Utc::now().to_rfc3339();
    let created_ts = chrono::DateTime::parse_from_rfc3339(&created_at)
        .map(|dt| dt.timestamp())
        .unwrap_or(0);
    let cedar_policy =
        TicketPolicyEngine::generate_permit_policy(id, "share-1", &constraints, created_ts);
    StoredIssuedTicket {
        id: id.to_string(),
        share_id: "share-1".to_string(),
        mode: "Read".to_string(),
        ticket: ticket_str.to_string(),
        status: TicketStatus::Pending,
        created_at,
        expires_at: None,
        use_count: 0,
        constraints,
        cedar_policy: Some(cedar_policy),
        link_expires_at: None,
    }
}

/// An issued ticket whose stored policy is absent — reachable when a
/// projection holds an `Issued` event written without one.
fn sample_issued_without_policy(id: &str, ticket_str: &str) -> StoredIssuedTicket {
    let mut ticket = sample_issued(id, ticket_str);
    ticket.cedar_policy = None;
    ticket
}

// ── Step 1: validate_local_ticket ────────────────────────────────────────────
/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
#[tokio::test]
async fn step1_returns_none_for_unknown_ticket() {
    let ctx = TestPipelineState::new().await;
    let result = validate_local_ticket(&ctx.state, "share-1", "nonexistent-ticket", "").await;
    assert!(result.is_ok());
    assert!(result.unwrap().is_none());
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
#[tokio::test]
async fn step1_validates_pending_ticket() {
    let ctx = TestPipelineState::new().await;
    let ticket = sample_issued("t-1", "ticket-string-abc");
    ctx.insert_issued(&ticket).await;

    let result = validate_local_ticket(&ctx.state, "share-1", "ticket-string-abc", "")
        .await
        .unwrap();
    assert!(result.is_some());
    let validated = result.unwrap();
    assert_eq!(validated.record.id, "t-1");
    assert!(!validated.already_bound);
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
#[tokio::test]
async fn step1_falls_back_to_entitlement_when_ticket_string_rebuilt() {
    let ctx = TestPipelineState::new().await;
    let ticket = sample_issued("t-1", "stored-doc-share-string");
    ctx.insert_issued(&ticket).await;

    emit_strict(
        &ctx.state.ticket_store,
        &[ticket_event(
            "t-1",
            TicketEvent::EntitlementCreated {
                entitlement_id: "ent-1".to_string(),
                max_uses: 1,
                link_expires_at: None,
            },
        )],
    )
    .await
    .expect("seed entitlement");

    // The joiner rebuilds the DocTicket string from the invite, so it may
    // differ byte-for-byte from the stored serialization — the lookup must
    // still resolve the ticket via the entitlement.
    let result = validate_local_ticket(&ctx.state, "share-1", "rebuilt-different-string", "ent-1")
        .await
        .unwrap();
    let validated = result.expect("ticket resolved via entitlement");
    assert_eq!(validated.record.id, "t-1");
}

/// Spec: specs/authorization.md § "Entitlement Security Properties" [AUTH-014]
#[tokio::test]
async fn step1_rejects_entitlement_fallback_for_another_space() {
    let ctx = TestPipelineState::new().await;
    let ticket = sample_issued("t-1", "stored-doc-share-string");
    ctx.insert_issued(&ticket).await;

    emit_strict(
        &ctx.state.ticket_store,
        &[
            ticket_event(
                "t-1",
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-1".to_string(),
                    max_uses: 1,
                    link_expires_at: None,
                },
            ),
            ticket_event("t-1", TicketEvent::Revoked),
        ],
    )
    .await
    .expect("seed entitlement and revoke ticket");

    let result =
        validate_local_ticket(&ctx.state, "share-2", "rebuilt-different-string", "ent-1").await;
    assert!(
        matches!(result, Err(kinhive_backend::error::AppError::Forbidden(_))),
        "entitlement of another space must be rejected with 403"
    );
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Revocation"
#[tokio::test]
async fn step1_rejects_revoked_ticket() {
    let ctx = TestPipelineState::new().await;
    let mut ticket = sample_issued("t-revoked", "revoked-ticket-str");
    ticket.status = TicketStatus::Revoked;
    ctx.insert_issued(&ticket).await;

    let result = validate_local_ticket(&ctx.state, "share-1", "revoked-ticket-str", "").await;
    assert!(result.is_err());
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Expiry Cleanup"
#[tokio::test]
async fn step1_rejects_expired_ticket() {
    let ctx = TestPipelineState::new().await;
    let mut ticket = sample_issued("t-expired", "expired-ticket-str");
    ticket.status = TicketStatus::Expired;
    ctx.insert_issued(&ticket).await;

    let result = validate_local_ticket(&ctx.state, "share-1", "expired-ticket-str", "").await;
    assert!(result.is_err());
}

/// A ticket whose stored policy is absent is denied, not read as unconstrained.
/// Spec: specs/authorization.md § "Entitlement Claim Flow" [AUTH-019]
#[tokio::test]
async fn step1_rejects_ticket_without_policy() {
    let ctx = TestPipelineState::new().await;
    let ticket = sample_issued_without_policy("t-no-policy", "no-policy-ticket-str");
    ctx.insert_issued(&ticket).await;

    let result = validate_local_ticket(&ctx.state, "share-1", "no-policy-ticket-str", "").await;
    assert!(
        matches!(result, Err(kinhive_backend::error::AppError::Forbidden(_))),
        "a ticket with no stored policy must be denied, not treated as unconstrained"
    );
}

// ── Step 2: validate_entitlement ─────────────────────────────────────────────
/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test]
async fn step2_rejects_nonexistent_entitlement() {
    let ctx = TestPipelineState::new().await;
    let ticket = sample_issued("t-1", "ticket-str-1");
    ctx.insert_issued(&ticket).await;

    let local = ValidatedLocalTicket {
        record: ticket,
        already_bound: false,
        consumer_peer_id: "peer-x".into(),
    };

    let result = validate_entitlement(&ctx.state, "nonexistent-ent", &local).await;
    assert!(result.is_err());
}

/// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime" [TLC-004]
#[tokio::test]
async fn step2_denies_a_lapsed_link_with_its_own_reason() {
    let ctx = TestPipelineState::new().await;
    let ticket = sample_issued("t-lapsed", "lapsed-ticket-str");
    ctx.insert_issued(&ticket).await;

    let link_expires_at = (chrono::Utc::now() - chrono::Duration::seconds(60)).to_rfc3339();
    emit_strict(
        &ctx.state.ticket_store,
        &[ticket_event(
            "t-lapsed",
            TicketEvent::EntitlementCreated {
                entitlement_id: "ent-lapsed".to_string(),
                max_uses: 1,
                link_expires_at: Some(link_expires_at),
            },
        )],
    )
    .await
    .expect("seed lapsed entitlement");

    let local = ValidatedLocalTicket {
        record: ticket,
        already_bound: false,
        consumer_peer_id: "peer-x".into(),
    };
    let result = validate_entitlement(&ctx.state, "ent-lapsed", &local).await;
    match result {
        Err(kinhive_backend::error::AppError::BadRequest(reason)) => {
            assert_eq!(reason, "invite link expired")
        }
        Err(other) => panic!("expected a bad request, got {other:?}"),
        Ok(_) => panic!("expected a lapsed-link rejection"),
    }
}

// ── Step 7: consume_local_ticket ─────────────────────────────────────────────
/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test]
async fn step7_returns_ticket_id_when_already_bound() {
    let ctx = TestPipelineState::new().await;
    let ticket = sample_issued("t-bound", "bound-ticket-str");
    ctx.insert_issued(&ticket).await;

    let local = ValidatedLocalTicket {
        record: ticket,
        already_bound: true,
        consumer_peer_id: "peer-self".into(),
    };

    let result = consume_local_ticket(&ctx.state, &local).await.unwrap();
    assert_eq!(result, Some("t-bound".to_string()));
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test]
async fn step7_binds_consumer_and_increments_use_count() {
    let ctx = TestPipelineState::new().await;
    let ticket = sample_issued("t-new", "new-ticket-str");
    ctx.insert_issued(&ticket).await;

    let consumer_peer_id = ctx.state.endpoint.id().to_string();
    let local = ValidatedLocalTicket {
        record: ticket.clone(),
        already_bound: false,
        consumer_peer_id: consumer_peer_id.clone(),
    };

    let result = consume_local_ticket(&ctx.state, &local).await.unwrap();
    assert_eq!(result, Some("t-new".to_string()));

    // Verify the projection reflects the bound consumer.
    let updated = ctx
        .state
        .ticket_store
        .get_projected_issued_ticket("t-new")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(updated.use_count, 1);
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Constraint System"
#[tokio::test]
async fn step7_claims_ticket_at_max_uses() {
    let ctx = TestPipelineState::new().await;
    let ticket = sample_issued_with_constraints(
        "t-max",
        "max-ticket-str",
        vec![TicketConstraint::MaxUses { max: 1 }],
    );
    ctx.insert_issued(&ticket).await;

    let consumer_peer_id = ctx.state.endpoint.id().to_string();
    let local = ValidatedLocalTicket {
        record: ticket.clone(),
        already_bound: false,
        consumer_peer_id,
    };

    consume_local_ticket(&ctx.state, &local).await.unwrap();

    // Verify the projection transitioned to Claimed
    let updated = ctx
        .state
        .ticket_store
        .get_projected_issued_ticket("t-max")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(updated.status, TicketStatus::Claimed);
}

// ── Step 8: finalize_join ────────────────────────────────────────────────────
/// Spec: specs/space-identity.md § "Space Creation"
#[tokio::test]
async fn step8_records_joined_ticket_and_activity() {
    let ctx = TestPipelineState::new().await;

    // Create a doc to get a valid namespace ID
    let doc = ctx.state.docs.create().await.unwrap();
    let doc_id = kinhive_backend::space_id_from_namespace(doc.id());

    let share = finalize_join(
        &ctx.state,
        doc_id,
        "raw-ticket-string".to_string(),
        Some("/tmp/test-root".to_string()),
        ShareCapability::Read,
        Some("t-consumed".to_string()),
        None,
    )
    .await
    .unwrap();

    assert_eq!(share.id, doc_id.to_string());
    assert_eq!(share.capability, ShareCapability::Read);
    assert_eq!(share.root_path, Some("/tmp/test-root".to_string()));

    // Verify a joined record was stored
    let joined = ctx.state.ticket_store.list_joined().await.unwrap();
    assert_eq!(joined.len(), 1);
    assert_eq!(joined[0].share_id, doc_id.to_string());
    assert_eq!(joined[0].issued_ticket_id, Some("t-consumed".to_string()));
}
