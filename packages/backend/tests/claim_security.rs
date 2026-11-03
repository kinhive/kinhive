//! Remote entitlement-claim enforcement regression tests.
//!
//! The claim ALPN on the ticket-issuing node must enforce the same Cedar
//! policy as the local join path: temporal expiry and use-count limits apply
//! to foreign joiners too, and an already-spent ticket cannot be re-claimed
//! by a different node.

mod common;

use std::sync::Arc;
use std::time::Duration;

use backend_rs::auth::AuthHook;
use backend_rs::entitlement_claim::{EntitlementClaimHandler, EntitlementClaimRequest};
use backend_rs::ticket_policy::{TicketPolicyEngine, TicketStatus};
use common::issue_ticket_helper::issue_ticket_with_constraints;
use common::share_ticket_flow::{create_share, join_share_raw};
use common::support::{TestNode, get_request, json_body, post_json};
use http::StatusCode;
use tower::ServiceExt;

/// Spec: specs/authorization.md § "Entitlement Claim Flow" [AUTH-001, AUTH-003]
#[tokio::test(flavor = "multi_thread")]
async fn foreign_claim_after_expiry_is_denied() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;
    let share = create_share(&node_a, "claim-expiry", None).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    let json = issue_ticket_with_constraints(
        &node_a,
        &share_id,
        r#"[{"type":"expires_after","durationSecs":1}]"#,
    )
    .await?;
    let invite = json["invite"].as_str().unwrap().to_owned();

    // Let the deadline pass without any enforcement tick flipping the status,
    // so only the policy evaluation can reject this claim.
    tokio::time::sleep(Duration::from_secs(3)).await;

    let (status, body) = join_share_raw(&node_b, &invite, "", None).await?;
    assert_ne!(
        status,
        StatusCode::OK,
        "claim after ExpiresAfter must be denied: {body}"
    );
    Ok(())
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow" [AUTH-003, AUTH-004]
#[tokio::test(flavor = "multi_thread")]
async fn foreign_claim_beyond_max_uses_is_denied() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;
    let node_c = TestNode::start().await?;
    let share = create_share(&node_a, "claim-max-uses", None).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    let json = issue_ticket_with_constraints(
        &node_a,
        &share_id,
        r#"[{"type":"max_uses","max":1},{"type":"expires_after","durationSecs":3600}]"#,
    )
    .await?;
    let invite = json["invite"].as_str().unwrap().to_owned();

    let (status, body) = join_share_raw(&node_b, &invite, "", None).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "first claim within max_uses must pass: {body}"
    );

    let (status, body) = join_share_raw(&node_c, &invite, "", None).await?;
    assert_ne!(
        status,
        StatusCode::OK,
        "claim beyond max_uses by another node must be denied: {body}"
    );
    Ok(())
}

/// Concurrent claimants of the same invite: exactly one node may win the
/// entitlement binding and receive a share grant (SEC-006 TOCTOU).
/// Spec: specs/authorization.md § "Entitlement Claim Flow" [AUTH-005]
#[tokio::test(flavor = "multi_thread")]
async fn concurrent_claims_grant_exactly_one_node() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let share = create_share(&node_a, "claim-race", None).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    let json = issue_ticket_with_constraints(
        &node_a,
        &share_id,
        r#"[{"type":"max_uses","max":1},{"type":"expires_after","durationSecs":3600}]"#,
    )
    .await?;
    let invite = json["invite"].as_str().unwrap().to_owned();

    let joiners = [
        TestNode::start().await?,
        TestNode::start().await?,
        TestNode::start().await?,
        TestNode::start().await?,
    ];
    let (first, second, third, fourth) = tokio::join!(
        join_share_raw(&joiners[0], &invite, "", None),
        join_share_raw(&joiners[1], &invite, "", None),
        join_share_raw(&joiners[2], &invite, "", None),
        join_share_raw(&joiners[3], &invite, "", None),
    );
    let results = [first?, second?, third?, fourth?];
    let successes = results
        .iter()
        .filter(|(status, _)| *status == StatusCode::OK)
        .count();
    assert_eq!(
        successes, 1,
        "exactly one concurrent claim may succeed: {results:?}"
    );

    let grants = node_a
        .state
        .ticket_store
        .projected_peer_grants_for_share(&share_id)
        .await?;
    assert_eq!(
        grants.len(),
        1,
        "only the binding winner may hold a share grant"
    );
    Ok(())
}

/// Race the claim critical section directly on one handler: without
/// serialization every claimant passes the unbound check before any of them
/// emits, so more than one node ends up bound and granted (SEC-006).
/// Spec: specs/authorization.md § "Entitlement Claim Flow" [AUTH-005]
#[tokio::test(flavor = "multi_thread")]
async fn racing_claims_on_one_handler_bind_exactly_one_node() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let share = create_share(&node_a, "claim-race-direct", None).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    let handler = EntitlementClaimHandler::new(
        node_a.state.ticket_store.clone(),
        AuthHook::new(),
        Arc::new(TicketPolicyEngine::new().map_err(|e| anyhow::anyhow!("{e}"))?),
    );

    for round in 0..3 {
        let json = issue_ticket_with_constraints(
            &node_a,
            &share_id,
            r#"[{"type":"max_uses","max":1},{"type":"expires_after","durationSecs":3600}]"#,
        )
        .await?;
        let invite = json["invite"].as_str().unwrap().to_owned();
        let ticket_str = invite
            .rsplit_once('#')
            .map(|(ticket, _)| ticket)
            .unwrap_or(&invite)
            .to_owned();
        let entitlement_id = json["entitlementId"].as_str().unwrap().to_owned();

        const CLAIMANTS: usize = 8;
        let barrier = Arc::new(tokio::sync::Barrier::new(CLAIMANTS));
        let mut handles = Vec::with_capacity(CLAIMANTS);
        for claimant in 0..CLAIMANTS {
            let handler = handler.clone();
            let barrier = barrier.clone();
            let req = EntitlementClaimRequest {
                ticket: ticket_str.clone(),
                entitlement_id: entitlement_id.clone(),
            };
            handles.push(tokio::spawn(async move {
                barrier.wait().await;
                handler
                    .process(format!("node-{round}-{claimant}"), req)
                    .await
            }));
        }

        let mut successes = 0;
        for handle in handles {
            if handle.await?.ok {
                successes += 1;
            }
        }
        assert_eq!(successes, 1, "round {round}: exactly one claimant may win");

        let grants = node_a
            .state
            .ticket_store
            .projected_peer_grants_for_share(&share_id)
            .await?;
        assert_eq!(
            grants.len(),
            round + 1,
            "round {round}: only the binding winner may hold a share grant"
        );
        assert_eq!(
            handler.live_claim_locks(),
            0,
            "round {round}: every claimant must release its lock entry"
        );
    }
    Ok(())
}

/// Per-ticket lock entries are reclaimed as claims settle: a node that has
/// served many tickets holds a lock only for the claims still in flight.
/// Spec: specs/authorization.md § "Entitlement Claim Flow" [AUTH-005]
#[tokio::test(flavor = "multi_thread")]
async fn claim_locks_are_reclaimed_after_claims_complete() -> anyhow::Result<()> {
    const CLAIMS: usize = 12;

    let node_a = TestNode::start().await?;
    let share = create_share(&node_a, "claim-lock-reclaim", None).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    let handler = EntitlementClaimHandler::new(
        node_a.state.ticket_store.clone(),
        AuthHook::new(),
        Arc::new(TicketPolicyEngine::new().map_err(|e| anyhow::anyhow!("{e}"))?),
    );
    assert_eq!(
        handler.live_claim_locks(),
        0,
        "a fresh handler holds no claim lock"
    );

    for claim in 0..CLAIMS {
        let json = issue_ticket_with_constraints(
            &node_a,
            &share_id,
            r#"[{"type":"max_uses","max":1},{"type":"expires_after","durationSecs":3600}]"#,
        )
        .await?;
        let invite = json["invite"].as_str().unwrap();
        let ticket = invite.rsplit_once('#').map_or(invite, |(ticket, _)| ticket);
        let response = handler
            .process(
                format!("reclaim-node-{claim}"),
                EntitlementClaimRequest {
                    ticket: ticket.to_owned(),
                    entitlement_id: json["entitlementId"].as_str().unwrap().to_owned(),
                },
            )
            .await;
        assert!(
            response.ok,
            "claim {claim} must succeed: {:?}",
            response.error
        );
        assert_eq!(
            handler.live_claim_locks(),
            0,
            "claim {claim} must release its lock entry"
        );
    }
    Ok(())
}

// ── Story 87: re-share after a passed redemption deadline ─────────────────────

async fn create_invite_with_expiry(
    node: &TestNode,
    space_id: &str,
    expires_at: &str,
) -> anyhow::Result<serde_json::Value> {
    let body = serde_json::json!({ "spaceId": space_id, "expiresAt": expires_at }).to_string();
    let resp = node
        .app
        .clone()
        .oneshot(post_json("/api/invites/create", body)?)
        .await?;
    json_body(resp).await
}

async fn list_invites(node: &TestNode, space_id: &str) -> anyhow::Result<serde_json::Value> {
    let resp = node
        .app
        .clone()
        .oneshot(
            http::Request::builder()
                .method("GET")
                .uri(format!("/api/invites/list?spaceId={space_id}"))
                .body(axum::body::Body::empty())?,
        )
        .await?;
    json_body(resp).await
}

fn listed_entitlement<'a>(
    items: &'a serde_json::Value,
    entitlement_id: &str,
) -> &'a serde_json::Value {
    items
        .as_array()
        .expect("invite list should be an array")
        .iter()
        .find(|item| item["entitlementId"] == entitlement_id)
        .expect("entitlement should be listed")
}

/// Spec: specs/ticket-lifecycle.md § "Re-Issue State Transitions"
#[tokio::test(flavor = "multi_thread")]
async fn reissued_invite_after_deadline_passes_is_claimable() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;
    let share = create_share(&node_a, "reissue-window", None).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    // First share with a redemption deadline already in the past: the ticket
    // and its entitlement are dead on arrival.
    let lapsed = create_invite_with_expiry(&node_a, &share_id, "2001-01-01T00:00:00Z").await?;
    let lapsed_ent = lapsed["entitlementId"].as_str().unwrap().to_owned();

    // Re-share with a fresh deadline.
    let fresh_expiry = (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
    let reissued = create_invite_with_expiry(&node_a, &share_id, &fresh_expiry).await?;
    let reissued_ent = reissued["entitlementId"].as_str().unwrap().to_owned();
    assert_ne!(
        reissued_ent, lapsed_ent,
        "re-share must create a fresh entitlement"
    );

    let items = list_invites(&node_a, &share_id).await?;
    let fresh_item = listed_entitlement(&items, &reissued_ent);
    assert_eq!(fresh_item["status"], "pending");
    assert_eq!(
        fresh_item["expiresAt"].as_str(),
        Some(fresh_expiry.as_str()),
        "the re-share window must apply to the fresh entitlement"
    );
    let lapsed_item = listed_entitlement(&items, &lapsed_ent);
    assert_eq!(
        lapsed_item["status"], "expired",
        "entitlements of the original expiry stay expired"
    );

    let (status, body) =
        join_share_raw(&node_b, reissued["invite"].as_str().unwrap(), "", None).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "the re-issued invite must be claimable: {body}"
    );
    Ok(())
}

/// Spec: specs/ticket-lifecycle.md § "Re-Issue State Transitions"
#[tokio::test(flavor = "multi_thread")]
async fn reissue_window_survives_projection_rebuild() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let share = create_share(&node_a, "reissue-rebuild", None).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    let _lapsed = create_invite_with_expiry(&node_a, &share_id, "2001-01-01T00:00:00Z").await?;

    let fresh_expiry = (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
    let reissued = create_invite_with_expiry(&node_a, &share_id, &fresh_expiry).await?;
    let reissued_ent = reissued["entitlementId"].as_str().unwrap().to_owned();

    node_a
        .state
        .ticket_store
        .rebuild_projection_caches()
        .await?;

    let ent = node_a
        .state
        .ticket_store
        .projected_entitlement_by_id(&reissued_ent)
        .await?
        .expect("re-issued entitlement should project");
    assert_eq!(ent.status, TicketStatus::Pending);
    assert_eq!(ent.expires_at.as_deref(), Some(fresh_expiry.as_str()));
    assert_eq!(ent.created_at, reissued["createdAt"].as_str().unwrap());

    let ticket = node_a
        .state
        .ticket_store
        .get_projected_issued_ticket(&ent.issued_ticket_id)
        .await?
        .expect("ticket should project");
    assert_eq!(ticket.status, TicketStatus::Pending);
    assert_eq!(ticket.expires_at.as_deref(), Some(fresh_expiry.as_str()));
    Ok(())
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Constraint Updates" [TLC-001]
#[tokio::test(flavor = "multi_thread")]
async fn foreign_claim_after_updated_time_limit_is_denied() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;
    let share = create_share(&node_a, "update-expiry", None).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    let json =
        issue_ticket_with_constraints(&node_a, &share_id, r#"[{"type":"max_uses","max":3}]"#)
            .await?;
    let invite = json["invite"].as_str().unwrap().to_owned();

    let issued_resp = node_a
        .app
        .clone()
        .oneshot(get_request("/api/tickets/issued")?)
        .await?;
    let issued = json_body(issued_resp).await?;
    let ticket_id = issued[0]["id"].as_str().unwrap().to_owned();

    let update_resp = node_a
        .app
        .clone()
        .oneshot(post_json(
            "/api/tickets/constraints",
            format!(
                r#"{{"id":"{ticket_id}","constraints":[{{"type":"expires_after","durationSecs":2}}]}}"#
            ),
        )?)
        .await?;
    assert_eq!(update_resp.status(), StatusCode::OK);

    tokio::time::sleep(Duration::from_secs(4)).await;

    let (status, body) = join_share_raw(&node_b, &invite, "", None).await?;
    assert_ne!(
        status,
        StatusCode::OK,
        "claim after the updated time limit must be denied: {body}"
    );
    Ok(())
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Constraint Updates" [TLC-001]
#[tokio::test(flavor = "multi_thread")]
async fn claim_within_updated_time_limit_still_works() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;
    let share = create_share(&node_a, "update-expiry-window", None).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    let json =
        issue_ticket_with_constraints(&node_a, &share_id, r#"[{"type":"max_uses","max":3}]"#)
            .await?;
    let invite = json["invite"].as_str().unwrap().to_owned();

    let issued_resp = node_a
        .app
        .clone()
        .oneshot(get_request("/api/tickets/issued")?)
        .await?;
    let issued = json_body(issued_resp).await?;
    let ticket_id = issued[0]["id"].as_str().unwrap().to_owned();

    let update_resp = node_a
        .app
        .clone()
        .oneshot(post_json(
            "/api/tickets/constraints",
            format!(
                r#"{{"id":"{ticket_id}","constraints":[{{"type":"expires_after","durationSecs":300}}]}}"#
            ),
        )?)
        .await?;
    assert_eq!(update_resp.status(), StatusCode::OK);

    let (status, body) = join_share_raw(&node_b, &invite, "", None).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "a claim within the updated time limit must pass: {body}"
    );
    Ok(())
}
