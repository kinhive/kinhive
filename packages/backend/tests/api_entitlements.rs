mod common;

use axum::body::Body;
use http::{Request, StatusCode};
use kinhive_backend::event_emitter::{emit, ticket_event};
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
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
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
        emit(
            &state.ticket_store,
            &[ticket_event(
                &ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-extra-list".to_string(),
                    max_uses: 1,
                },
            )],
        )
        .await;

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
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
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
                format!(r#"{{"spaceId":"{}"}}"#, share_id),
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
        emit(
            &state.ticket_store,
            &[ticket_event(
                &ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: "ent-extra-cascade".to_string(),
                    max_uses: 1,
                },
            )],
        )
        .await;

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
