mod common;

use axum::body::Body;
use http::{Request, StatusCode};
use kinhive_backend::event_emitter::{emit_strict, ticket_event};
use tower::ServiceExt;

use common::support::{json_body, post_json, with_app, with_app_state};

/// Spec: specs/authorization.md § "Directional Trust Model"
#[tokio::test]
async fn invite_create_returns_valid_invite_string() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a share first.
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Invite Test","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(create_resp.status(), StatusCode::OK);
        let share = json_body(create_resp).await?;
        let space_id = share["id"].as_str().expect("share id").to_owned();

        // Create an invite for the share.
        let invite_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, space_id),
            )?)
            .await?;
        assert_eq!(invite_resp.status(), StatusCode::OK);
        let invite = json_body(invite_resp).await?;

        let invite_str = invite["invite"].as_str().expect("invite string");
        assert!(
            invite_str.starts_with("kinhive1_"),
            "invite should start with prefix"
        );

        // Verify the invite can be deserialized back.
        let parsed = kinhive_backend::space_invite::SpaceInvite::from_string_repr(invite_str)?;
        assert_eq!(parsed.space_id, space_id);
        assert!(!parsed.entitlement_id.is_empty());
        assert_eq!(parsed.source_nodes.len(), 1);
        assert_eq!(parsed.source_nodes[0].node_id, state.our_node_id);

        // Verify entitlement was created.
        let ent_id = invite["entitlementId"].as_str().expect("entitlement_id");
        assert_eq!(ent_id, parsed.entitlement_id);

        // Verify created_at is present.
        assert!(invite["createdAt"].is_string());

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Directional Trust Model"
#[tokio::test]
async fn invite_create_rejects_invalid_space_id() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(post_json(
                "/api/invites/create",
                r#"{"spaceId":"not-a-real-space","linkTtlSecs":3600}"#,
            )?)
            .await?;
        assert_ne!(resp.status(), StatusCode::OK);
        Ok(())
    })
    .await
}

// ── GET /api/invites/list ─────────────────────────────────────────────────────

/// Spec: specs/ticket-lifecycle.md § "Invite String Format"
#[tokio::test]
async fn invite_list_returns_entitlements_for_space() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a space
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"List Test","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let share = json_body(resp).await?;
        let space_id = share["id"].as_str().unwrap().to_owned();

        // Create first invite
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{space_id}","linkTtlSecs":3600}}"#),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let first_invite = json_body(resp).await?;
        let first_ent_id = first_invite["entitlementId"].as_str().unwrap().to_owned();

        // Simulate claiming the first entitlement to trigger ReIssued path.
        // Both EntitlementClaimed and ConsumerBound are needed: the reducer
        // transitions Pending→Claimed only on ConsumerBound (use_count check).
        let tickets = state.ticket_store.list_projected_issued_tickets().await?;
        let ticket = tickets.iter().find(|t| t.share_id == space_id).unwrap();
        use kinhive_backend::ticket_reducer::TicketEvent as TE;
        let events = vec![
            ticket_event(
                &ticket.id,
                TE::EntitlementClaimed {
                    entitlement_id: first_ent_id.clone(),
                    claimer_node_id: "fake-node-for-test".into(),
                },
            ),
            ticket_event(
                &ticket.id,
                TE::ConsumerBound {
                    consumer_peer_id: "fake-node-for-test".into(),
                },
            ),
        ];
        emit_strict(&state.ticket_store, &events).await?;

        // Create second invite (should trigger ReIssued + new entitlement)
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{space_id}","linkTtlSecs":3600}}"#),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let second_invite = json_body(resp).await?;
        let second_ent_id = second_invite["entitlementId"].as_str().unwrap().to_owned();
        assert_ne!(
            first_ent_id, second_ent_id,
            "second invite should have a different entitlement"
        );

        // List invites for the space — should have 2 entitlements
        let resp = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/invites/list?spaceId={space_id}"))
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let items = json_body(resp).await?;
        let items = items.as_array().unwrap();
        assert_eq!(items.len(), 2, "expected 2 entitlements, got {:?}", items);

        // Verify statuses: one Claimed, one Pending
        let statuses: Vec<&str> = items
            .iter()
            .map(|i| i["status"].as_str().unwrap())
            .collect();
        assert!(statuses.contains(&"pending"));
        assert!(statuses.contains(&"claimed"));

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime" [TLC-004]
#[tokio::test]
async fn invite_list_reports_whether_each_invite_was_redeemed() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let space_id = create_share(&app, "Bound Flag").await?;

        // A multi-use invite stays `pending` after its first claim, so the list
        // has to say it is bound; an untouched invite reads unbound.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                serde_json::json!({
                    "spaceId": &space_id,
                    "linkTtlSecs": 3600,
                    "constraints": [{"type": "max_uses", "max": 2}],
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let bound_invite = json_body(resp).await?;
        let bound_id = bound_invite["entitlementId"]
            .as_str()
            .expect("entitlement id")
            .to_owned();

        let tickets = state.ticket_store.list_projected_issued_tickets().await?;
        let ticket = tickets
            .iter()
            .find(|ticket| ticket.share_id == space_id)
            .unwrap();
        use kinhive_backend::ticket_reducer::TicketEvent as TE;
        emit_strict(
            &state.ticket_store,
            &[ticket_event(
                &ticket.id,
                TE::EntitlementClaimed {
                    entitlement_id: bound_id.clone(),
                    claimer_node_id: "fake-bound-node".into(),
                },
            )],
        )
        .await?;

        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                serde_json::json!({ "spaceId": &space_id, "linkTtlSecs": 3600 }).to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let unbound_invite = json_body(resp).await?;
        let unbound_id = unbound_invite["entitlementId"]
            .as_str()
            .expect("entitlement id")
            .to_owned();

        let resp = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/invites/list?spaceId={space_id}"))
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let items = json_body(resp).await?;
        let items = items.as_array().expect("invite list");

        let bound = items
            .iter()
            .find(|item| item["entitlementId"] == bound_id.as_str())
            .expect("claimed invite is listed");
        assert_eq!(bound["bound"], true, "a claimed invite is bound");
        assert_eq!(
            bound["status"], "pending",
            "a half-used multi-use invite is still pending"
        );

        let unbound = items
            .iter()
            .find(|item| item["entitlementId"] == unbound_id.as_str())
            .expect("untouched invite is listed");
        assert_eq!(unbound["bound"], false, "an untouched invite is unbound");

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Invite String Format"
#[tokio::test]
async fn invite_list_returns_empty_for_unknown_space() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/invites/list?spaceId=nonexistent-space-id")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let items = json_body(resp).await?;
        assert_eq!(items.as_array().unwrap().len(), 0);
        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Self-Join Rejection" [JOIN-001]
#[tokio::test]
async fn redeem_own_invite_returns_bad_request() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        // Create a share.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Self Join Test","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let share = json_body(resp).await?;
        let space_id = share["id"].as_str().unwrap();

        // Create an invite (which includes this node as source).
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{space_id}","linkTtlSecs":3600}}"#),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let invite = json_body(resp).await?;
        let invite_str = invite["invite"].as_str().unwrap();

        // Attempt to redeem our own invite — should be rejected.
        let resp = app
            .oneshot(post_json(
                "/api/invites/redeem",
                format!(r#"{{"invite":"{invite_str}"}}"#),
            )?)
            .await?;
        assert_eq!(
            resp.status(),
            StatusCode::BAD_REQUEST,
            "self-join should be rejected"
        );
        let body = json_body(resp).await?;
        let msg = body["error"].as_str().unwrap_or("");
        assert!(
            msg.contains("self-join"),
            "error should mention self-join, got: {msg}"
        );

        Ok(())
    })
    .await
}

// ── Invite link lifetime ─────────────────────────────────────────────────────

const LINK_TTL_REQUIRED: &str = "linkTtlSecs is required and must be a positive number of seconds";
const LINK_OUTLIVES_ACCESS: &str = "invite link cannot outlive the access it grants";

async fn create_share(app: &axum::Router, name: &str) -> anyhow::Result<String> {
    let resp = app
        .clone()
        .oneshot(post_json(
            "/api/shareCreate",
            format!(r#"{{"name":"{name}","rootPath":null}}"#),
        )?)
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let share = json_body(resp).await?;
    Ok(share["id"].as_str().expect("share id").to_owned())
}

async fn issued_tickets(app: &axum::Router) -> anyhow::Result<serde_json::Value> {
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/tickets/issued")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    json_body(resp).await
}

/// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime" [TLC-004]
#[tokio::test]
async fn invite_create_requires_a_positive_link_ttl() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let space_id = create_share(&app, "Link TTL Required").await?;

        for body in [
            format!(r#"{{"spaceId":"{space_id}"}}"#),
            format!(r#"{{"spaceId":"{space_id}","linkTtlSecs":0}}"#),
            format!(r#"{{"spaceId":"{space_id}","linkTtlSecs":-1}}"#),
        ] {
            let resp = app
                .clone()
                .oneshot(post_json("/api/invites/create", body.clone())?)
                .await?;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "body: {body}");
            let error = json_body(resp).await?;
            assert_eq!(
                error["error"].as_str(),
                Some(LINK_TTL_REQUIRED),
                "a missing, zero or negative TTL shares one reason"
            );
        }

        let tickets = issued_tickets(&app).await?;
        assert_eq!(
            tickets.as_array().map(Vec::len),
            Some(0),
            "a rejected create must not issue a ticket: {tickets}"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime" [TLC-004]
#[tokio::test]
async fn invite_create_rejects_a_link_outliving_its_access() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let expires_at = (chrono::Utc::now() + chrono::Duration::seconds(60)).to_rfc3339();
        for (name, body) in [
            (
                "Outlives Explicit Expiry",
                serde_json::json!({
                    "spaceId": create_share(&app, "Outlives Explicit Expiry").await?,
                    "linkTtlSecs": 3600,
                    "expiresAt": expires_at,
                }),
            ),
            (
                "Outlives Constraint Window",
                serde_json::json!({
                    "spaceId": create_share(&app, "Outlives Constraint Window").await?,
                    "linkTtlSecs": 120,
                    "constraints": [{"type": "expires_after", "durationSecs": 60}],
                }),
            ),
        ] {
            let resp = app
                .clone()
                .oneshot(post_json("/api/invites/create", body.to_string())?)
                .await?;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "case: {name}");
            let error = json_body(resp).await?;
            assert_eq!(
                error["error"].as_str(),
                Some(LINK_OUTLIVES_ACCESS),
                "case: {name}"
            );
        }

        let tickets = issued_tickets(&app).await?;
        assert_eq!(
            tickets.as_array().map(Vec::len),
            Some(0),
            "a rejected create must not issue a ticket: {tickets}"
        );

        // Equal deadlines are allowed, and so is a link with no access term.
        let equal_space = create_share(&app, "Equal Deadlines").await?;
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                serde_json::json!({
                    "spaceId": &equal_space,
                    "linkTtlSecs": 60,
                    "constraints": [{"type": "expires_after", "durationSecs": 60}],
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);

        let open_space = create_share(&app, "No Access Term").await?;
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                serde_json::json!({ "spaceId": &open_space, "linkTtlSecs": 3600 }).to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime"
#[tokio::test]
async fn invite_list_reports_a_lapsed_link_as_expired() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let space_id = create_share(&app, "Lapsed Link").await?;

        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                serde_json::json!({
                    "spaceId": &space_id,
                    "linkTtlSecs": 1,
                    "constraints": [{"type": "expires_after", "durationSecs": 3600}],
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let created = json_body(resp).await?;
        let entitlement_id = created["entitlementId"].as_str().unwrap().to_owned();
        let link_expires_at = created["linkExpiresAt"]
            .as_str()
            .expect("create response carries the link deadline")
            .to_owned();
        let created_at = chrono::DateTime::parse_from_rfc3339(
            created["createdAt"].as_str().expect("createdAt"),
        )?;
        let deadline = chrono::DateTime::parse_from_rfc3339(&link_expires_at)?;
        assert_eq!(
            (deadline.timestamp() - created_at.timestamp()) as u64,
            1,
            "the link deadline counts from createdAt"
        );

        tokio::time::sleep(std::time::Duration::from_secs(2)).await;

        let resp = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/invites/list?spaceId={space_id}"))
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let items = json_body(resp).await?;
        let item = items
            .as_array()
            .expect("invite list")
            .iter()
            .find(|item| item["entitlementId"] == entitlement_id.as_str())
            .expect("issued invite is listed");
        assert_eq!(item["status"], "expired", "a lapsed link reads as expired");
        assert_eq!(
            item["linkExpiresAt"].as_str(),
            Some(link_expires_at.as_str())
        );
        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime" [TLC-004]
#[tokio::test]
async fn a_second_invite_cannot_outlive_the_ticket_it_joins() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let space_id = create_share(&app, "Extend Bound").await?;
        let expires_at = (chrono::Utc::now() + chrono::Duration::seconds(4)).to_rfc3339();
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                serde_json::json!({
                    "spaceId": &space_id,
                    "linkTtlSecs": 2,
                    "expiresAt": expires_at,
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);

        // The second link lands on the same pending ticket, whose access window
        // ends sooner than a fresh ten-second link would.
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;

        let resp = app
            .oneshot(post_json(
                "/api/invites/create",
                serde_json::json!({ "spaceId": &space_id, "linkTtlSecs": 10 }).to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let error = json_body(resp).await?;
        assert_eq!(error["error"].as_str(), Some(LINK_OUTLIVES_ACCESS));
        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime" [TLC-004]
#[tokio::test]
async fn a_second_invite_cannot_outlive_a_constraint_only_access_window() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let space_id = create_share(&app, "Extend Constraint Bound").await?;
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                serde_json::json!({
                    "spaceId": &space_id,
                    "linkTtlSecs": 2,
                    "constraints": [{"type": "expires_after", "durationSecs": 4}],
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);

        let resp = app
            .oneshot(post_json(
                "/api/invites/create",
                serde_json::json!({ "spaceId": &space_id, "linkTtlSecs": 10 }).to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let error = json_body(resp).await?;
        assert_eq!(error["error"].as_str(), Some(LINK_OUTLIVES_ACCESS));
        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Determinism and Conflict Handling"
#[tokio::test]
async fn a_pending_ticket_with_an_elapsed_constraint_window_is_reissued() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let space_id = create_share(&app, "Elapsed Constraint Window").await?;
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                serde_json::json!({
                    "spaceId": &space_id,
                    "linkTtlSecs": 1,
                    "constraints": [{"type": "expires_after", "durationSecs": 1}],
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let first = json_body(resp).await?;
        let first_entitlement = first["entitlementId"]
            .as_str()
            .expect("first entitlement id")
            .to_owned();

        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;

        let resp = app
            .oneshot(post_json(
                "/api/invites/create",
                serde_json::json!({ "spaceId": &space_id, "linkTtlSecs": 10 }).to_string(),
            )?)
            .await?;
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "an elapsed constraint window must re-issue, not lock the space out"
        );
        let second = json_body(resp).await?;
        let second_entitlement = second["entitlementId"]
            .as_str()
            .expect("second entitlement id")
            .to_owned();
        let first_ticket = state
            .ticket_store
            .projected_entitlement_by_id(&first_entitlement)
            .await?
            .expect("first entitlement projects")
            .issued_ticket_id;
        let second_ticket = state
            .ticket_store
            .projected_entitlement_by_id(&second_entitlement)
            .await?
            .expect("second entitlement projects")
            .issued_ticket_id;
        assert_eq!(
            first_ticket, second_ticket,
            "an elapsed window must re-issue on the same ticket"
        );
        Ok(())
    })
    .await
}
