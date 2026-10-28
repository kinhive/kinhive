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
use backend_rs::ticket_policy::TicketPolicyEngine;
use common::issue_ticket_helper::issue_ticket_with_constraints;
use common::share_ticket_flow::{create_share, join_share_raw};
use common::support::TestNode;
use http::StatusCode;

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
    }
    Ok(())
}
