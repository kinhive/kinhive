//! Integration tests for the entitlement store and Cedar entitlement policies.

use tempfile::tempdir;

use backend_rs::entitlement_store::StoredEntitlement;
use backend_rs::ticket_policy::{
    TicketConstraint, TicketPolicyEngine, TicketStatus, default_constraints,
};
use backend_rs::ticket_store::{SqliteTicketStore, StoredIssuedTicket};

// ── Helpers ──────────────────────────────────────────────────────────────────

async fn fresh_store() -> (SqliteTicketStore, tempfile::TempDir) {
    let dir = tempdir().expect("temp dir");
    let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3"))
        .await
        .expect("store init");
    (store, dir)
}

fn sample_issued(id: &str, ticket_str: &str) -> StoredIssuedTicket {
    StoredIssuedTicket {
        id: id.to_string(),
        share_id: "share-1".to_string(),
        mode: "Read".to_string(),
        ticket: ticket_str.to_string(),
        status: TicketStatus::Pending,
        created_at: chrono::Utc::now().to_rfc3339(),
        expires_at: None,
        use_count: 0,
        constraints: default_constraints(),
        cedar_policy: None,
    }
}

fn sample_entitlement(ent_id: &str, ticket_id: &str) -> StoredEntitlement {
    StoredEntitlement {
        entitlement_id: ent_id.to_string(),
        issued_ticket_id: ticket_id.to_string(),
        grantee_node_id: None,
        status: TicketStatus::Pending,
        max_uses: 1,
        use_count: 0,
        expires_at: None,
        created_at: chrono::Utc::now().to_rfc3339(),
        cedar_policy: None,
    }
}

// ── Basic CRUD ───────────────────────────────────────────────────────────────

/// Spec: specs/ticket-lifecycle.md § "Entitlement Creation"
#[tokio::test]
async fn insert_and_retrieve_entitlement() {
    let (store, _dir) = fresh_store().await;
    store
        .insert_issued(&sample_issued("t-1", "iroh-abc"))
        .await
        .unwrap();

    let ent = sample_entitlement("ent-1", "t-1");
    store.insert_entitlement(&ent).await.unwrap();

    let fetched = store.get_entitlement_by_id("ent-1").await.unwrap().unwrap();
    assert_eq!(fetched.entitlement_id, "ent-1");
    assert_eq!(fetched.issued_ticket_id, "t-1");
    assert!(fetched.grantee_node_id.is_none());
    assert_eq!(fetched.status, TicketStatus::Pending);
    assert_eq!(fetched.max_uses, 1);
    assert_eq!(fetched.use_count, 0);
}

/// Spec: specs/ticket-lifecycle.md § "Entitlement Listing"
#[tokio::test]
async fn list_entitlements_for_ticket() {
    let (store, _dir) = fresh_store().await;
    store
        .insert_issued(&sample_issued("t-1", "iroh-abc"))
        .await
        .unwrap();

    store
        .insert_entitlement(&sample_entitlement("ent-1", "t-1"))
        .await
        .unwrap();
    store
        .insert_entitlement(&sample_entitlement("ent-2", "t-1"))
        .await
        .unwrap();

    let list = store.list_entitlements_for_ticket("t-1").await.unwrap();
    assert_eq!(list.len(), 2);

    // Different ticket has none
    let empty = store.list_entitlements_for_ticket("t-999").await.unwrap();
    assert!(empty.is_empty());
}

// ── Claim flow ───────────────────────────────────────────────────────────────

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test]
async fn claim_binds_grantee_node_id() {
    let (store, _dir) = fresh_store().await;
    store
        .insert_issued(&sample_issued("t-1", "iroh-abc"))
        .await
        .unwrap();
    store
        .insert_entitlement(&sample_entitlement("ent-1", "t-1"))
        .await
        .unwrap();

    let claimed = store.claim_entitlement("ent-1", "node-A").await.unwrap();
    assert_eq!(claimed.grantee_node_id.as_deref(), Some("node-A"));
    assert_eq!(claimed.use_count, 1);
    assert_eq!(claimed.status, TicketStatus::Claimed); // max_uses=1, used 1
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test]
async fn claim_rejects_different_node() {
    let (store, _dir) = fresh_store().await;
    store
        .insert_issued(&sample_issued("t-1", "iroh-abc"))
        .await
        .unwrap();
    store
        .insert_entitlement(&sample_entitlement("ent-1", "t-1"))
        .await
        .unwrap();

    // First claim binds to node-A
    store.claim_entitlement("ent-1", "node-A").await.unwrap();

    // Second claim from node-B must fail (already claimed)
    let err = store
        .claim_entitlement("ent-1", "node-B")
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("claimed by another node"),
        "unexpected error: {err}"
    );
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test]
async fn claim_idempotent_for_same_node() {
    let (store, _dir) = fresh_store().await;
    store
        .insert_issued(&sample_issued("t-1", "iroh-abc"))
        .await
        .unwrap();
    store
        .insert_entitlement(&sample_entitlement("ent-1", "t-1"))
        .await
        .unwrap();

    let first = store.claim_entitlement("ent-1", "node-A").await.unwrap();
    assert_eq!(first.status, TicketStatus::Claimed);

    // Re-claim from same node should succeed (idempotent)
    let second = store.claim_entitlement("ent-1", "node-A").await.unwrap();
    assert_eq!(second.status, TicketStatus::Claimed);
    assert_eq!(second.use_count, 1); // Not incremented again
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test]
async fn claim_multi_use_entitlement() {
    let (store, _dir) = fresh_store().await;
    store
        .insert_issued(&sample_issued("t-1", "iroh-abc"))
        .await
        .unwrap();

    let mut ent = sample_entitlement("ent-1", "t-1");
    ent.max_uses = 3;
    store.insert_entitlement(&ent).await.unwrap();

    // First claim
    let c1 = store.claim_entitlement("ent-1", "node-A").await.unwrap();
    assert_eq!(c1.use_count, 1);
    assert_eq!(c1.status, TicketStatus::Pending); // Still pending (1 < 3)
    assert_eq!(c1.grantee_node_id.as_deref(), Some("node-A"));

    // Second claim from same node
    let c2 = store.claim_entitlement("ent-1", "node-A").await.unwrap();
    assert_eq!(c2.use_count, 2);
    assert_eq!(c2.status, TicketStatus::Pending); // Still pending (2 < 3)

    // Third claim from same node reaches max
    let c3 = store.claim_entitlement("ent-1", "node-A").await.unwrap();
    assert_eq!(c3.use_count, 3);
    assert_eq!(c3.status, TicketStatus::Claimed); // Now claimed (3 >= 3)
}

// ── Revocation ───────────────────────────────────────────────────────────────

/// Spec: specs/ticket-lifecycle.md § "Entitlement Revocation"
#[tokio::test]
async fn revoke_entitlement() {
    let (store, _dir) = fresh_store().await;
    store
        .insert_issued(&sample_issued("t-1", "iroh-abc"))
        .await
        .unwrap();
    store
        .insert_entitlement(&sample_entitlement("ent-1", "t-1"))
        .await
        .unwrap();

    store.revoke_entitlement("ent-1").await.unwrap();

    let fetched = store.get_entitlement_by_id("ent-1").await.unwrap().unwrap();
    assert_eq!(fetched.status, TicketStatus::Revoked);
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test]
async fn claim_revoked_entitlement_fails() {
    let (store, _dir) = fresh_store().await;
    store
        .insert_issued(&sample_issued("t-1", "iroh-abc"))
        .await
        .unwrap();
    store
        .insert_entitlement(&sample_entitlement("ent-1", "t-1"))
        .await
        .unwrap();

    store.revoke_entitlement("ent-1").await.unwrap();

    let err = store
        .claim_entitlement("ent-1", "node-A")
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("revoked"),
        "unexpected error: {err}"
    );
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Revocation"
#[tokio::test]
async fn revoke_all_for_ticket_cascades() {
    let (store, _dir) = fresh_store().await;
    store
        .insert_issued(&sample_issued("t-1", "iroh-abc"))
        .await
        .unwrap();
    store
        .insert_entitlement(&sample_entitlement("ent-1", "t-1"))
        .await
        .unwrap();
    store
        .insert_entitlement(&sample_entitlement("ent-2", "t-1"))
        .await
        .unwrap();

    let revoked = store
        .revoke_all_entitlements_for_ticket("t-1")
        .await
        .unwrap();
    assert_eq!(revoked, 2);

    let ent1 = store.get_entitlement_by_id("ent-1").await.unwrap().unwrap();
    let ent2 = store.get_entitlement_by_id("ent-2").await.unwrap().unwrap();
    assert_eq!(ent1.status, TicketStatus::Revoked);
    assert_eq!(ent2.status, TicketStatus::Revoked);
}

// ── Expiry ───────────────────────────────────────────────────────────────────

/// Spec: specs/ticket-lifecycle.md § "Ticket Expiry Cleanup"
#[tokio::test]
async fn expire_due_entitlements() {
    let (store, _dir) = fresh_store().await;
    store
        .insert_issued(&sample_issued("t-1", "iroh-abc"))
        .await
        .unwrap();

    let mut ent = sample_entitlement("ent-1", "t-1");
    // Set expires_at to the past
    ent.expires_at = Some("2020-01-01T00:00:00Z".to_string());
    store.insert_entitlement(&ent).await.unwrap();

    let expired = store.expire_due_entitlements().await.unwrap();
    assert_eq!(expired, 1);

    let fetched = store.get_entitlement_by_id("ent-1").await.unwrap().unwrap();
    assert_eq!(fetched.status, TicketStatus::Expired);
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test]
async fn claim_expired_entitlement_fails() {
    let (store, _dir) = fresh_store().await;
    store
        .insert_issued(&sample_issued("t-1", "iroh-abc"))
        .await
        .unwrap();

    let mut ent = sample_entitlement("ent-1", "t-1");
    ent.expires_at = Some("2020-01-01T00:00:00Z".to_string());
    store.insert_entitlement(&ent).await.unwrap();

    let err = store
        .claim_entitlement("ent-1", "node-A")
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("expired"),
        "unexpected error: {err}"
    );
}

// ── Cedar policy integration ─────────────────────────────────────────────────

/// Spec: specs/authorization.md § "Entitlement Security Properties"
#[tokio::test]
async fn entitlement_cedar_policy_allows_first_join() {
    let engine = TicketPolicyEngine::new().unwrap();
    let constraints = vec![TicketConstraint::single_use()];
    let policy =
        TicketPolicyEngine::generate_entitlement_permit_policy("ent-1", "share-1", &constraints, 0);

    let ctx = backend_rs::ticket_policy::JoinContext {
        current_timestamp: 100,
        use_count: 0,
    };
    let decision = engine.evaluate_entitlement_join("ent-1", "share-1", &policy, &ctx);
    assert!(
        decision.allowed,
        "first join should be allowed: {}",
        decision.reason
    );
}

/// Spec: specs/authorization.md § "Entitlement Security Properties"
#[tokio::test]
async fn entitlement_cedar_policy_denies_exhausted() {
    let engine = TicketPolicyEngine::new().unwrap();
    let constraints = vec![TicketConstraint::single_use()];
    let policy =
        TicketPolicyEngine::generate_entitlement_permit_policy("ent-1", "share-1", &constraints, 0);

    let ctx = backend_rs::ticket_policy::JoinContext {
        current_timestamp: 100,
        use_count: 1, // Already used
    };
    let decision = engine.evaluate_entitlement_join("ent-1", "share-1", &policy, &ctx);
    assert!(!decision.allowed, "exhausted entitlement should be denied");
}

/// Spec: specs/authorization.md § "Entitlement Security Properties"
#[tokio::test]
async fn entitlement_forbid_overrides_permit() {
    let engine = TicketPolicyEngine::new().unwrap();
    let constraints = vec![TicketConstraint::unlimited()];
    let permit =
        TicketPolicyEngine::generate_entitlement_permit_policy("ent-1", "share-1", &constraints, 0);
    let forbid = TicketPolicyEngine::generate_entitlement_forbid_policy("ent-1", "share-1");
    let combined = format!("{permit}\n{forbid}");

    let ctx = backend_rs::ticket_policy::JoinContext {
        current_timestamp: 100,
        use_count: 0,
    };
    let decision = engine.evaluate_entitlement_join("ent-1", "share-1", &combined, &ctx);
    assert!(!decision.allowed, "forbid should override permit");
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Constraint System"
#[tokio::test]
async fn entitlement_time_window_enforcement() {
    let engine = TicketPolicyEngine::new().unwrap();
    let constraints = vec![
        TicketConstraint::unlimited(),
        TicketConstraint::ExpiresAfter {
            duration_secs: 3600,
        },
    ];
    let policy = TicketPolicyEngine::generate_entitlement_permit_policy(
        "ent-1",
        "share-1",
        &constraints,
        1000, // created_at timestamp
    );

    // Within window (1000 + 3600 = 4600, current = 2000 < 4600)
    let ctx_ok = backend_rs::ticket_policy::JoinContext {
        current_timestamp: 2000,
        use_count: 0,
    };
    let decision = engine.evaluate_entitlement_join("ent-1", "share-1", &policy, &ctx_ok);
    assert!(
        decision.allowed,
        "within time window should be allowed: {}",
        decision.reason
    );

    // Outside window (current = 5000 >= 4600)
    let ctx_expired = backend_rs::ticket_policy::JoinContext {
        current_timestamp: 5000,
        use_count: 0,
    };
    let decision = engine.evaluate_entitlement_join("ent-1", "share-1", &policy, &ctx_expired);
    assert!(!decision.allowed, "outside time window should be denied");
}

// ── Entitlement not found ────────────────────────────────────────────────────

/// Spec: specs/ticket-lifecycle.md § "Entitlement Revocation"
#[tokio::test]
async fn claim_nonexistent_entitlement_fails() {
    let (store, _dir) = fresh_store().await;
    let err = store
        .claim_entitlement("ent-nonexistent", "node-A")
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("not found"),
        "unexpected error: {err}"
    );
}

/// Spec: specs/ticket-lifecycle.md § "Entitlement Revocation"
#[tokio::test]
async fn revoke_nonexistent_entitlement_fails() {
    let (store, _dir) = fresh_store().await;
    let err = store
        .revoke_entitlement("ent-nonexistent")
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("not found"),
        "unexpected error: {err}"
    );
}
