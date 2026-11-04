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
                format!(r#"{{"spaceId":"{}"}}"#, space_id),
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
                r#"{"spaceId":"not-a-real-space"}"#,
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
                format!(r#"{{"spaceId":"{space_id}"}}"#),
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
                format!(r#"{{"spaceId":"{space_id}"}}"#),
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
                format!(r#"{{"spaceId":"{space_id}"}}"#),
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
