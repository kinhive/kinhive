mod common;

use axum::body::Body;
use http::{Request, StatusCode};
use kinhive_backend::event_emitter::{emit_strict, peer_event, ticket_event};
use kinhive_backend::ticket_reducer::TicketEvent;
use tower::ServiceExt;

use common::support::{json_body, post_json, with_app, with_app_state};

/// Spec: specs/ticket-lifecycle.md § "Entitlement Listing"
#[tokio::test]
async fn entitlements_list_returns_entitlements_for_ticket() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"List Ent","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        // Create 1 invite (creates the ticket + 1 entitlement)
        let issue_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
            )?)
            .await?;
        assert_eq!(issue_resp.status(), StatusCode::OK);

        // Get ticket_id from the issued tickets list
        let issued_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        let issued_list = json_body(issued_resp).await?;
        let ticket_id = issued_list[0]["id"].as_str().unwrap().to_owned();

        // Add a second entitlement via event emission
        emit_strict(
            &state.ticket_store,
            &[ticket_event(
                &ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-extra-list".to_string(),
                    max_uses: 1,
                    link_expires_at: None,
                },
            )],
        )
        .await?;

        let list_resp = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/entitlements?ticketId={}", ticket_id))
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(list_resp.status(), StatusCode::OK);
        let list = json_body(list_resp).await?;
        let items = list.as_array().unwrap();
        assert_eq!(items.len(), 2);

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Entitlement Revocation"
#[tokio::test]
async fn entitlement_revoke_marks_revoked() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Revoke Ent","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let issue_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
            )?)
            .await?;
        let issued = json_body(issue_resp).await?;
        let ent_id = issued["entitlementId"].as_str().unwrap().to_owned();

        let revoke_resp = app
            .oneshot(post_json(
                "/api/entitlements/revoke",
                format!(r#"{{"entitlementId":"{}"}}"#, ent_id),
            )?)
            .await?;
        assert_eq!(revoke_resp.status(), StatusCode::OK);
        let revoked = json_body(revoke_resp).await?;
        assert_eq!(revoked["status"], "revoked");
        assert_eq!(revoked["entitlementId"], ent_id);

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Entitlement Revocation"
#[tokio::test]
async fn entitlement_revoke_nonexistent_returns_404() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(post_json(
                "/api/entitlements/revoke",
                r#"{"entitlementId":"nonexistent-id"}"#,
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Revocation"
#[tokio::test]
async fn ticket_revoke_cascades_to_entitlements() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Cascade","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        // Create 1 invite (creates the ticket + 1 entitlement)
        let issue_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
            )?)
            .await?;
        assert_eq!(issue_resp.status(), StatusCode::OK);

        // Get ticket_id from the issued tickets list
        let issued_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        let issued_list = json_body(issued_resp).await?;
        let ticket_id = issued_list[0]["id"].as_str().unwrap().to_owned();

        // Add a second entitlement via event emission
        emit_strict(
            &state.ticket_store,
            &[ticket_event(
                &ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-extra-cascade".to_string(),
                    max_uses: 1,
                    link_expires_at: None,
                },
            )],
        )
        .await?;

        // Revoke the ticket
        let revoke_resp = app
            .clone()
            .oneshot(post_json(
                "/api/tickets/revoke",
                format!(r#"{{"id":"{}"}}"#, ticket_id),
            )?)
            .await?;
        assert_eq!(revoke_resp.status(), StatusCode::OK);

        // Entitlements should also be revoked
        let list_resp = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/entitlements?ticketId={}", ticket_id))
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(list_resp.status(), StatusCode::OK);
        let list = json_body(list_resp).await?;
        let items = list.as_array().unwrap();
        assert_eq!(items.len(), 2);
        for item in items {
            assert_eq!(
                item["status"], "revoked",
                "entitlement should be cascade-revoked"
            );
        }

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime"
#[tokio::test]
async fn revoking_a_pending_invite_leaves_other_grants_intact() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Revoke Pending Invite","rootPath":null}"#,
            )?)
            .await?;
        let share_id = json_body(create_resp).await?["id"]
            .as_str()
            .unwrap()
            .to_owned();

        let issue = |app: axum::Router, share_id: String| async move {
            let resp = app
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{share_id}","linkTtlSecs":3600}}"#),
                )?)
                .await?;
            assert_eq!(resp.status(), StatusCode::OK);
            json_body(resp).await
        };
        let first = issue(app.clone(), share_id.clone()).await?;
        let second = issue(app.clone(), share_id.clone()).await?;
        let first_ent = first["entitlementId"].as_str().unwrap().to_owned();
        let second_ent = second["entitlementId"].as_str().unwrap().to_owned();

        let peer = "pending-revoke-peer";
        emit_strict(
            &state.ticket_store,
            &[peer_event(
                peer,
                kinhive_backend::peer_reducer::PeerEvent::GrantCreated {
                    node_id: peer.to_string(),
                    share_id: share_id.clone(),
                    capability: "Read".to_string(),
                    entitlement_id: Some(second_ent.clone()),
                    grant_id: kinhive_backend::services::window_service::new_grant_id(),
                    epoch: 0,
                },
            )],
        )
        .await?;

        let revoke_resp = app
            .clone()
            .oneshot(post_json(
                "/api/entitlements/revoke",
                format!(r#"{{"entitlementId":"{first_ent}"}}"#),
            )?)
            .await?;
        assert_eq!(revoke_resp.status(), StatusCode::OK);
        assert_eq!(json_body(revoke_resp).await?["status"], "revoked");

        let grants = state
            .ticket_store
            .projected_peer_grants_for_node(peer)
            .await?;
        assert_eq!(
            grants.len(),
            1,
            "revoking an unclaimed invite must not touch a grant held through another one"
        );
        assert_eq!(
            grants[0].granted_via_entitlement_id.as_deref(),
            Some(second_ent.as_str())
        );

        let entitlements = state
            .ticket_store
            .projected_entitlements_for_space(&share_id)
            .await?;
        let second = entitlements
            .iter()
            .find(|entitlement| entitlement.entitlement_id == second_ent)
            .expect("second entitlement projects");
        assert_eq!(
            second.status,
            kinhive_backend::ticket_policy::TicketStatus::Pending,
            "the sibling invite stays claimable"
        );
        Ok(())
    })
    .await
}
