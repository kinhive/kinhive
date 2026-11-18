//! Remote entitlement-claim enforcement regression tests.
//!
//! The claim ALPN on the ticket-issuing node must enforce the same Cedar
//! policy as the local join path: temporal expiry and use-count limits apply
//! to foreign joiners too, and an already-spent ticket cannot be re-claimed
//! by a different node.

mod common;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use common::issue_ticket_helper::{issue_ticket, issue_ticket_with_constraints};
use common::share_ticket_flow::{create_share, join_share_raw};
use common::support::{TestNode, get_request, json_body, max_uses_from_constraints, post_json};
use http::StatusCode;
use kinhive_backend::auth::AuthHook;
use kinhive_backend::entitlement_claim::{EntitlementClaimHandler, EntitlementClaimRequest};
use kinhive_backend::event_emitter::{emit_strict, ticket_event};
use kinhive_backend::handlers::join_pipeline::{consume_local_ticket, validate_local_ticket};
use kinhive_backend::services::share_service;
use kinhive_backend::ticket_policy::{
    JoinContext, TicketConstraint, TicketPolicyEngine, TicketStatus,
};
use kinhive_backend::ticket_reducer::TicketEvent;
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

/// Consecutive invites for one Space are independent links: three calls before
/// any claim produce three strings that three distinct nodes redeem in turn,
/// and the fourth claim against the same ticket is refused.
/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
#[tokio::test(flavor = "multi_thread")]
async fn three_invites_for_one_space_admit_three_distinct_nodes() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let share = create_share(&node_a, "invite-per-recipient", None).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    let mut invites = Vec::new();
    for _ in 0..3 {
        let issued = issue_ticket(&node_a, &share_id, "Read").await?;
        invites.push(issued["invite"].as_str().unwrap().to_owned());
    }
    assert_eq!(
        invites.iter().collect::<BTreeSet<_>>().len(),
        3,
        "each invite call must return its own string: {invites:?}"
    );

    let joiners = [
        TestNode::start().await?,
        TestNode::start().await?,
        TestNode::start().await?,
    ];
    for (joiner, invite) in joiners.iter().zip(&invites) {
        let (status, body) = join_share_raw(joiner, invite, "", None).await?;
        assert_eq!(
            status,
            StatusCode::OK,
            "each link must admit its own node: {body}"
        );
    }

    let latecomer = TestNode::start().await?;
    let (status, body) = join_share_raw(&latecomer, &invites[0], "", None).await?;
    assert_ne!(
        status,
        StatusCode::OK,
        "a fourth claim against the same ticket must be refused: {body}"
    );
    Ok(())
}

/// A link minted after another link was claimed is still claimable, and the
/// node that already bound its link keeps rejoining it idempotently.
/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
#[tokio::test(flavor = "multi_thread")]
async fn invite_minted_after_a_claim_stays_claimable() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;
    let node_c = TestNode::start().await?;
    let share = create_share(&node_a, "invite-after-claim", None).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    let first = issue_ticket(&node_a, &share_id, "Read").await?;
    let first_invite = first["invite"].as_str().unwrap().to_owned();
    let second = issue_ticket(&node_a, &share_id, "Read").await?;
    let second_invite = second["invite"].as_str().unwrap().to_owned();
    assert_ne!(
        first_invite, second_invite,
        "each invite call must return its own string"
    );

    let (status, body) = join_share_raw(&node_b, &first_invite, "", None).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "first link must be claimable: {body}"
    );

    let (status, body) = join_share_raw(&node_b, &first_invite, "", None).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "the bound node's re-join must stay idempotent: {body}"
    );

    let (status, body) = join_share_raw(&node_c, &second_invite, "", None).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "a link minted before the first claim must survive it: {body}"
    );

    let ticket = node_a
        .state
        .ticket_store
        .list_projected_issued_tickets()
        .await?
        .into_iter()
        .find(|ticket| ticket.share_id == share_id)
        .expect("the space ticket projects");
    assert_eq!(
        node_a
            .state
            .ticket_store
            .projected_consumer_count(&ticket.id)
            .await?,
        2,
        "two distinct nodes bound two consumer slots"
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

    let handler = EntitlementClaimHandler::new(
        node_a.state.ticket_store.clone(),
        AuthHook::new(),
        Arc::new(TicketPolicyEngine::new().map_err(|e| anyhow::anyhow!("{e}"))?),
    );

    for round in 0..3 {
        let share = create_share(&node_a, &format!("claim-race-direct-{round}"), None).await?;
        let share_id = share["id"].as_str().unwrap().to_owned();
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
            1,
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
        let share = create_share(&node_a, &format!("claim-lock-reclaim-{claim}"), None).await?;
        let share_id = share["id"].as_str().unwrap().to_owned();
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
    let body = serde_json::json!({
        "spaceId": space_id,
        "linkTtlSecs": 3600,
        "expiresAt": expires_at,
    })
    .to_string();
    let resp = node
        .app
        .clone()
        .oneshot(post_json("/api/invites/create", body)?)
        .await?;
    json_body(resp).await
}

/// Create an invite with an explicit access deadline, link lifetime and
/// constraint set.
async fn create_invite_with_window(
    node: &TestNode,
    space_id: &str,
    expires_at: Option<&str>,
    link_ttl_secs: i64,
    constraints_json: &str,
) -> anyhow::Result<serde_json::Value> {
    let mut body = serde_json::json!({
        "spaceId": space_id,
        "linkTtlSecs": link_ttl_secs,
        "constraints": serde_json::from_str::<serde_json::Value>(constraints_json)?,
    });
    if let Some(expires_at) = expires_at {
        body["expiresAt"] = serde_json::Value::String(expires_at.to_owned());
    }
    let resp = node
        .app
        .clone()
        .oneshot(post_json("/api/invites/create", body.to_string())?)
        .await?;
    json_body(resp).await
}

/// Issue an invite whose access window has already lapsed on return.
async fn create_lapsed_invite(
    node: &TestNode,
    space_id: &str,
) -> anyhow::Result<serde_json::Value> {
    let expires_at = (chrono::Utc::now() + chrono::Duration::seconds(1)).to_rfc3339();
    let body = serde_json::json!({
        "spaceId": space_id,
        "linkTtlSecs": 1,
        "expiresAt": expires_at,
    })
    .to_string();
    let resp = node
        .app
        .clone()
        .oneshot(post_json("/api/invites/create", body)?)
        .await?;
    let invite = json_body(resp).await?;
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    Ok(invite)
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

    // First share with a redemption deadline that lapses before the re-share.
    let lapsed = create_lapsed_invite(&node_a, &share_id).await?;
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

    let lapsed = create_lapsed_invite(&node_a, &share_id).await?;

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
    // The entitlement is anchored to the re-issue, not to the original
    // issuance: its creation is the append time of its own event, which lands
    // just after the response's service clock (nanoseconds there, milliseconds
    // in the envelope), and never the lapsed invite's creation.
    let ent_created = chrono::DateTime::parse_from_rfc3339(&ent.created_at)?;
    let reissued_created =
        chrono::DateTime::parse_from_rfc3339(reissued["createdAt"].as_str().unwrap())?;
    let lapsed_created =
        chrono::DateTime::parse_from_rfc3339(lapsed["createdAt"].as_str().unwrap())?;
    assert!(
        ent_created >= reissued_created,
        "created after the re-issue"
    );
    assert!(
        ent_created - reissued_created < chrono::Duration::seconds(5),
        "created with the re-issue, not later"
    );
    assert!(
        ent_created > lapsed_created,
        "not the original issuance time"
    );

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

/// A lapsed pending ticket re-shared with a single-use window adopts that
/// window's claim cap: the one claim spends the ticket, so the next share
/// cannot raise the cap back over the consumer already bound.
/// Spec: specs/ticket-lifecycle.md § "Re-Issue State Transitions"
#[tokio::test(flavor = "multi_thread")]
async fn reissued_single_use_window_replaces_a_raised_cap() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;
    let node_c = TestNode::start().await?;
    let share = create_share(&node_a, "reissue-single-use", None).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    // A pending ticket that admits three claims, on a window that lapses
    // without an `expiresAt`: the ticket keeps projecting as pending.
    let first = create_invite_with_window(
        &node_a,
        &share_id,
        None,
        1,
        r#"[{"type":"max_uses","max":3},{"type":"expires_after","durationSecs":2}]"#,
    )
    .await?;
    let first_entitlement = first["entitlementId"].as_str().unwrap().to_owned();
    let ticket_id = node_a
        .state
        .ticket_store
        .projected_entitlement_by_id(&first_entitlement)
        .await?
        .expect("first entitlement projects")
        .issued_ticket_id;

    tokio::time::sleep(Duration::from_secs(3)).await;

    let reissued_expiry = (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
    let reissued = create_invite_with_window(
        &node_a,
        &share_id,
        Some(&reissued_expiry),
        1800,
        r#"[{"type":"max_uses","max":1}]"#,
    )
    .await?;
    let opened = node_a
        .state
        .ticket_store
        .get_projected_issued_ticket(&ticket_id)
        .await?
        .expect("ticket should project");
    assert_eq!(
        opened.status,
        TicketStatus::Pending,
        "the elapsed window must re-issue the ticket, not extend it"
    );

    let (status, body) =
        join_share_raw(&node_b, reissued["invite"].as_str().unwrap(), "", None).await?;
    assert_eq!(
        status,
        StatusCode::OK,
        "the single-use re-share must be claimable once: {body}"
    );

    let spent = node_a
        .state
        .ticket_store
        .get_projected_issued_ticket(&ticket_id)
        .await?
        .expect("ticket should project");
    assert_eq!(
        spent.status,
        TicketStatus::Claimed,
        "one claim fills a single-use window, so the ticket cannot stay pending"
    );

    // The next share re-issues instead of sizing a new cap over the bound
    // consumer, and the fresh link stays unclaimable.
    let after = create_invite_with_window(
        &node_a,
        &share_id,
        Some(&reissued_expiry),
        1800,
        r#"[{"type":"max_uses","max":1}]"#,
    )
    .await?;
    let sized = node_a
        .state
        .ticket_store
        .get_projected_issued_ticket(&ticket_id)
        .await?
        .expect("ticket should project");
    assert_eq!(
        max_uses_from_constraints(&sized.constraints),
        1,
        "a re-share must not raise the cap over the consumer already bound"
    );

    let (status, body) =
        join_share_raw(&node_c, after["invite"].as_str().unwrap(), "", None).await?;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "a spent single-use window must not refund a consumer slot: {body}"
    );
    assert!(
        body["error"]
            .as_str()
            .unwrap_or_default()
            .contains("ticket policy denied"),
        "the denial must name the ticket policy, got {body}"
    );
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

// ── Story 115: the issued ticket's policy gates a remote claim ────────────────

/// A ticket consumed by a join denies a remote claim on a fresh entitlement
/// minted from it: re-sharing reopens the usage window, it does not refund
/// consumer slots.
/// Spec: specs/authorization.md § "Entitlement Claim Flow" [AUTH-019]
#[tokio::test(flavor = "multi_thread")]
async fn ticket_consumed_by_a_join_denies_a_remote_claim_on_a_reissued_entitlement()
-> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;
    let share = create_share(&node_a, "ticket-policy-reissue", None).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    let first =
        issue_ticket_with_constraints(&node_a, &share_id, r#"[{"type":"max_uses","max":1}]"#)
            .await?;
    let invite = first["invite"].as_str().unwrap().to_owned();
    let first_entitlement = first["entitlementId"].as_str().unwrap().to_owned();

    // The local join consumes the ticket through the steps redeem_invite runs.
    let local = validate_local_ticket(&node_a.state, &share_id, &invite, &first_entitlement)
        .await?
        .expect("the issuer resolves its own ticket");
    assert!(!local.already_bound);
    let ticket_id = local.record.id.clone();
    consume_local_ticket(&node_a.state, &local).await?;
    assert_eq!(
        node_a
            .state
            .ticket_store
            .projected_consumer_count(&ticket_id)
            .await?,
        1,
        "the local join must consume the ticket's only slot"
    );

    let reissued =
        issue_ticket_with_constraints(&node_a, &share_id, r#"[{"type":"max_uses","max":1}]"#)
            .await?;
    let reissued_entitlement = reissued["entitlementId"].as_str().unwrap().to_owned();
    assert_ne!(
        reissued_entitlement, first_entitlement,
        "re-sharing a consumed ticket must mint a fresh entitlement"
    );

    let (status, body) =
        join_share_raw(&node_b, reissued["invite"].as_str().unwrap(), "", None).await?;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "a fresh entitlement must not refund a consumer slot: {body}"
    );
    assert!(
        body["error"]
            .as_str()
            .unwrap_or_default()
            .contains("ticket policy denied"),
        "the denial must name the ticket policy, got {body}"
    );
    assert_eq!(
        node_a
            .state
            .ticket_store
            .projected_consumer_count(&ticket_id)
            .await?,
        1,
        "a denied claim must not bind a consumer"
    );
    Ok(())
}

/// Constraints tightened after issue reach the remote claim, judged against
/// the projected consumer count rather than a stale per-record use count.
/// Spec: specs/authorization.md § "Entitlement Claim Flow" [AUTH-019]
#[tokio::test(flavor = "multi_thread")]
async fn remote_claim_follows_constraints_tightened_after_issue() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let node_b = TestNode::start().await?;
    let node_c = TestNode::start().await?;
    let share = create_share(&node_a, "ticket-policy-tighten", None).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    let issued = share_service::issue_ticket(
        &node_a.state,
        &share_id,
        "Read",
        None,
        Some(vec![TicketConstraint::MaxUses { max: 3 }]),
        2,
        Some(3600),
    )
    .await?;
    let ticket_id = issued.ticket_id.clone();
    let ticket_str = issued.ticket_string.clone();
    let first_entitlement = issued.entitlements[0].entitlement_id.clone();
    let second_entitlement = issued.entitlements[1].entitlement_id.clone();

    let local = validate_local_ticket(&node_a.state, &share_id, &ticket_str, &first_entitlement)
        .await?
        .expect("the issuer resolves its own ticket");
    consume_local_ticket(&node_a.state, &local).await?;

    let handler = EntitlementClaimHandler::new(
        node_a.state.ticket_store.clone(),
        AuthHook::new(),
        node_a.state.policy_engine.clone(),
    );
    let claim = |entitlement_id: &str| EntitlementClaimRequest {
        ticket: ticket_str.clone(),
        entitlement_id: entitlement_id.to_string(),
    };

    // One consumer is bound and max_uses is 3, so the claim passes.
    let allowed = handler
        .process(node_b.state.our_node_id.clone(), claim(&first_entitlement))
        .await;
    assert!(
        allowed.ok,
        "a claim within the ticket's remaining slots must pass: {:?}",
        allowed.error
    );

    let update_resp = node_a
        .app
        .clone()
        .oneshot(post_json(
            "/api/tickets/constraints",
            format!(r#"{{"id":"{ticket_id}","constraints":[{{"type":"max_uses","max":1}}]}}"#),
        )?)
        .await?;
    assert_eq!(update_resp.status(), StatusCode::OK);

    let denied = handler
        .process(node_c.state.our_node_id.clone(), claim(&second_entitlement))
        .await;
    assert!(
        !denied.ok,
        "the tightened max_uses must deny the second consumer"
    );
    assert_eq!(
        denied.error.as_deref(),
        Some("ticket policy denied"),
        "the ticket policy, not the entitlement policy, must deny this claim"
    );
    assert_eq!(
        node_a
            .state
            .ticket_store
            .projected_consumer_count(&ticket_id)
            .await?,
        2,
        "a denied claim must not bind a consumer"
    );
    Ok(())
}

/// A re-claim by the already bound consumer stays idempotent: it passes on an
/// exhausted ticket and consumes no further slot.
/// Spec: specs/authorization.md § "Entitlement Claim Flow" [AUTH-019]
#[tokio::test(flavor = "multi_thread")]
async fn reclaim_by_the_bound_node_stays_idempotent() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    let share = create_share(&node_a, "claim-reclaim-idempotent", None).await?;
    let share_id = share["id"].as_str().unwrap().to_owned();

    let json =
        issue_ticket_with_constraints(&node_a, &share_id, r#"[{"type":"max_uses","max":1}]"#)
            .await?;
    let ticket_str = json["invite"].as_str().unwrap().to_owned();
    let entitlement_id = json["entitlementId"].as_str().unwrap().to_owned();

    let handler = EntitlementClaimHandler::new(
        node_a.state.ticket_store.clone(),
        AuthHook::new(),
        node_a.state.policy_engine.clone(),
    );
    let claimant = node_a.state.our_node_id.clone();
    let request = || EntitlementClaimRequest {
        ticket: ticket_str.clone(),
        entitlement_id: entitlement_id.clone(),
    };

    let first = handler.process(claimant.clone(), request()).await;
    assert!(first.ok, "the first claim must bind: {:?}", first.error);
    let ticket_id = node_a
        .state
        .ticket_store
        .projected_entitlement_by_id(&entitlement_id)
        .await?
        .expect("entitlement projects")
        .issued_ticket_id;
    let bound_slots = node_a
        .state
        .ticket_store
        .projected_consumer_count(&ticket_id)
        .await?;
    assert_eq!(bound_slots, 1, "the first claim binds one slot");

    let second = handler.process(claimant, request()).await;
    assert!(
        second.ok,
        "the bound consumer's re-claim must stay idempotent: {:?}",
        second.error
    );
    assert_eq!(
        node_a
            .state
            .ticket_store
            .projected_consumer_count(&ticket_id)
            .await?,
        bound_slots,
        "a re-claim must not consume another consumer slot"
    );
    let ticket = node_a
        .state
        .ticket_store
        .get_projected_issued_ticket(&ticket_id)
        .await?
        .expect("ticket projects");
    assert_eq!(ticket.use_count, bound_slots);
    Ok(())
}

/// A ticket whose stored policy is absent denies on the remote path, the same
/// rule the local join path applies.
/// Spec: specs/authorization.md § "Entitlement Claim Flow" [AUTH-019]
#[tokio::test(flavor = "multi_thread")]
async fn ticket_without_policy_denies_remote_claim() -> anyhow::Result<()> {
    let node_a = TestNode::start().await?;
    emit_strict(
        &node_a.state.ticket_store,
        &[
            ticket_event(
                "t-no-policy",
                TicketEvent::Issued {
                    ticket_id: "t-no-policy".to_string(),
                    share_id: "share-no-policy".to_string(),
                    mode: "Read".to_string(),
                    ticket: "ticket-no-policy".to_string(),
                    created_at: chrono::Utc::now().to_rfc3339(),
                    expires_at: None,
                    constraints: vec![TicketConstraint::MaxUses { max: 1 }],
                    cedar_policy: None,
                    entitlement_count: 1,
                    max_uses_per_entitlement: 1,
                    link_expires_at: None,
                },
            ),
            ticket_event(
                "t-no-policy",
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-no-policy".to_string(),
                    max_uses: 1,
                    link_expires_at: None,
                },
            ),
        ],
    )
    .await?;

    // The entitlement policy of this ticket allows an unbound claim, so only
    // the ticket gate can deny it.
    let entitlement = node_a
        .state
        .ticket_store
        .projected_entitlement_by_id("ent-no-policy")
        .await?
        .expect("entitlement projects");
    let entitlement_decision = node_a.state.policy_engine.evaluate_entitlement_join(
        &entitlement.entitlement_id,
        "share-no-policy",
        entitlement
            .cedar_policy
            .as_deref()
            .expect("entitlement carries a policy"),
        &JoinContext {
            current_timestamp: chrono::Utc::now().timestamp(),
            use_count: 0,
        },
    );
    assert!(
        entitlement_decision.allowed,
        "discriminator: the entitlement gate allows this claim"
    );

    let handler = EntitlementClaimHandler::new(
        node_a.state.ticket_store.clone(),
        AuthHook::new(),
        node_a.state.policy_engine.clone(),
    );
    let response = handler
        .process(
            "claimant-node".to_string(),
            EntitlementClaimRequest {
                ticket: "ticket-no-policy".to_string(),
                entitlement_id: "ent-no-policy".to_string(),
            },
        )
        .await;
    assert_eq!(
        response.error.as_deref(),
        Some("ticket policy denied"),
        "a ticket with no stored policy must deny the claim"
    );
    Ok(())
}
