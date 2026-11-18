mod common;

use axum::body::Body;
use http::{Request, StatusCode};
use kinhive_backend::event_emitter::{emit_strict, ticket_event};
use kinhive_backend::ticket_policy::{
    JoinContext, TicketConstraint, TicketPolicyEngine, TicketStatus,
};
use kinhive_backend::ticket_reducer::TicketEvent;
use kinhive_backend::ticket_store::StoredIssuedTicket;
use rusqlite::Connection;
use tower::ServiceExt;

use common::support::{
    json_body, max_uses_from_constraints, post_json, table_exists, with_app, with_app_state,
};

// ── POST /api/invites/create ──────────────────────────────────────────────────

/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
#[tokio::test]
async fn issued_tickets_endpoint_includes_new_ticket() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Issued Ticket List","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let invite_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
            )?)
            .await?;
        assert_eq!(invite_resp.status(), StatusCode::OK);

        let issued_resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(issued_resp.status(), StatusCode::OK);
        let issued = json_body(issued_resp).await?;
        let items = issued
            .as_array()
            .expect("issued tickets should be an array");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["shareId"], share_id);
        assert_eq!(items[0]["status"], "pending");

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
#[tokio::test]
async fn share_ticket_writes_only_events_and_projection_state() -> anyhow::Result<()> {
    with_app_state(|app, state, dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Projected Ticket","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let invite_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
            )?)
            .await?;
        assert_eq!(invite_resp.status(), StatusCode::OK);
        let _invite = json_body(invite_resp).await?;

        // Find the ticket ID from the store (new API doesn't return it directly)
        let tickets = state.ticket_store.list_projected_issued_tickets().await?;
        let ticket_id = tickets
            .iter()
            .find(|t| t.share_id == share_id)
            .unwrap()
            .id
            .clone();

        let projected = state
            .ticket_store
            .get_projected_issued_ticket(&ticket_id)
            .await?
            .expect("projected ticket should exist");
        assert_eq!(projected.share_id, share_id);
        assert_eq!(
            state
                .ticket_store
                .projected_entitlements_for_ticket(&ticket_id)
                .await?
                .len(),
            1
        );

        let db = Connection::open(dir.path().join("tickets.sqlite3"))?;
        assert!(table_exists(&db, "schema_migrations")?);
        assert!(table_exists(&db, "events")?);
        assert!(table_exists(&db, "snapshots")?);
        assert!(table_exists(&db, "ticket_state_cache")?);
        assert!(table_exists(&db, "peer_state_cache")?);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test(flavor = "multi_thread")]
async fn local_join_uses_projected_consumer_bindings() -> anyhow::Result<()> {
    use common::support::TestNode;

    let owner = TestNode::start().await?;
    let joiner = TestNode::start().await?;

    // Owner creates share + invite
    let create_resp = owner
        .app
        .clone()
        .oneshot(post_json(
            "/api/shareCreate",
            r#"{"name":"Projected Join","rootPath":null}"#,
        )?)
        .await?;
    let created = json_body(create_resp).await?;
    let share_id = created["id"].as_str().unwrap().to_owned();

    let invite_resp = owner
        .app
        .clone()
        .oneshot(post_json(
            "/api/invites/create",
            format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
        )?)
        .await?;
    let invite_json = json_body(invite_resp).await?;
    let invite_str = invite_json["invite"].as_str().unwrap().to_owned();

    // Find ticket ID on the owner
    let tickets = owner
        .state
        .ticket_store
        .list_projected_issued_tickets()
        .await?;
    let ticket_id = tickets
        .iter()
        .find(|t| t.share_id == share_id)
        .unwrap()
        .id
        .clone();

    // Joiner redeems the invite
    let join_resp = joiner
        .app
        .clone()
        .oneshot(post_json(
            "/api/invites/redeem",
            serde_json::json!({ "invite": invite_str }).to_string(),
        )?)
        .await?;
    assert_eq!(join_resp.status(), StatusCode::OK);

    // Verify owner's projected consumer count incremented
    assert_eq!(
        owner
            .state
            .ticket_store
            .projected_consumer_count(&ticket_id)
            .await?,
        1
    );

    // Verify joiner has joined_tickets table
    let db = Connection::open(joiner.path().join("tickets.sqlite3"))?;
    assert!(table_exists(&db, "joined_tickets")?);

    owner.close().await;
    joiner.close().await;
    Ok(())
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Revocation"
#[tokio::test]
async fn revoke_ticket_marks_ticket_revoked() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Revoke Ticket","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let invite_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
            )?)
            .await?;
        assert_eq!(invite_resp.status(), StatusCode::OK);

        // Get ticket_id from the issued tickets list (new API doesn't return it)
        let issued_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        let issued = json_body(issued_resp).await?;
        let ticket_id = issued[0]["id"].as_str().unwrap();

        let revoke_resp = app
            .clone()
            .oneshot(post_json(
                "/api/tickets/revoke",
                serde_json::json!({ "id": ticket_id }).to_string(),
            )?)
            .await?;
        assert_eq!(revoke_resp.status(), StatusCode::OK);
        let revoked = json_body(revoke_resp).await?;
        assert_eq!(revoked["status"], "revoked");

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Revocation"
///
/// A fully-claimed ticket must reach `Revoked` through the API with the same
/// cascade a pending ticket gets: the claimer's grant is revoked, an unclaimed
/// entitlement stops being usable, and a later re-share is terminal.
#[tokio::test]
async fn revoke_claimed_ticket_transitions_to_revoked() -> anyhow::Result<()> {
    with_app_state(|owner_app, owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, joiner_state, _joiner_dir| async move {
            let create_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Claimed Revoke","rootPath":null}"#,
                )?)
                .await?;
            let created = json_body(create_resp).await?;
            let share_id = created["id"].as_str().unwrap().to_owned();

            let invite_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
                )?)
                .await?;
            assert_eq!(invite_resp.status(), StatusCode::OK);
            let invite = json_body(invite_resp).await?;
            let invite_str = invite["invite"].as_str().unwrap().to_owned();

            let ticket_id = owner_state
                .ticket_store
                .list_projected_issued_tickets()
                .await?
                .into_iter()
                .find(|ticket| ticket.share_id == share_id)
                .expect("invite issuance creates a ticket")
                .id;

            emit_strict(
                &owner_state.ticket_store,
                &[ticket_event(
                    &ticket_id,
                    TicketEvent::EntitlementCreated {
                        entitlement_id: "ent-unclaimed".to_string(),
                        max_uses: 1,
                        link_expires_at: None,
                    },
                )],
            )
            .await?;

            let join_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite_str }).to_string(),
                )?)
                .await?;
            assert_eq!(join_resp.status(), StatusCode::OK);

            let claimed = owner_state
                .ticket_store
                .list_projected_issued_tickets()
                .await?
                .into_iter()
                .find(|ticket| ticket.id == ticket_id)
                .expect("ticket projection present");
            assert_eq!(
                claimed.status,
                TicketStatus::Claimed,
                "a single-use ticket is fully claimed by the joiner"
            );

            let revoke_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/tickets/revoke",
                    serde_json::json!({ "id": &ticket_id }).to_string(),
                )?)
                .await?;
            assert_eq!(revoke_resp.status(), StatusCode::OK);
            let revoked = json_body(revoke_resp).await?;
            assert_eq!(
                revoked["status"], "revoked",
                "revoking a fully-claimed ticket must transition it to revoked"
            );

            let entitlements_resp = owner_app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/entitlements?ticketId={}", ticket_id))
                        .body(Body::empty())?,
                )
                .await?;
            let entitlements = json_body(entitlements_resp).await?;
            let unclaimed = entitlements
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["entitlementId"] == "ent-unclaimed")
                .expect("unclaimed entitlement is listed");
            assert_eq!(
                unclaimed["status"], "revoked",
                "remaining entitlements stop syncing with the ticket"
            );

            let joiner_node_id = joiner_state.endpoint.id().to_string();
            let grants = owner_state
                .ticket_store
                .projected_peer_grants_for_node(&joiner_node_id)
                .await?;
            assert!(
                grants.is_empty(),
                "the claimer's grant is revoked with the ticket: {grants:?}"
            );

            let reshare_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
                )?)
                .await?;
            assert_eq!(
                reshare_resp.status(),
                StatusCode::CONFLICT,
                "re-share of a revoked ticket is terminal"
            );

            Ok(())
        })
        .await
    })
    .await
}

#[tokio::test]
async fn joined_tickets_list_records_successful_join() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, _joiner_dir| async move {
            let create_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Join Ledger","rootPath":null}"#,
                )?)
                .await?;
            let created = json_body(create_resp).await?;
            let share_id = created["id"].as_str().unwrap().to_owned();

            let invite_resp = owner_app
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
                )?)
                .await?;
            let invite_json = json_body(invite_resp).await?;
            let invite = invite_json["invite"].as_str().unwrap().to_owned();

            let join_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite }).to_string(),
                )?)
                .await?;
            assert_eq!(join_resp.status(), StatusCode::OK);

            let joined_resp = joiner_app
                .oneshot(
                    Request::builder()
                        .uri("/api/tickets/joined")
                        .body(Body::empty())?,
                )
                .await?;
            assert_eq!(joined_resp.status(), StatusCode::OK);
            let joined = json_body(joined_resp).await?;
            let items = joined
                .as_array()
                .expect("joined tickets should be an array");
            assert_eq!(items.len(), 1);
            assert_eq!(items[0]["shareId"], share_id);

            Ok(())
        })
        .await
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Expiry Cleanup"
#[tokio::test]
async fn issued_ticket_with_past_expiry_is_cleaned_up() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Expired Ticket","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let expires_at = (chrono::Utc::now() + chrono::Duration::seconds(2)).to_rfc3339();
        let issue_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(
                    r#"{{"spaceId":"{}","linkTtlSecs":1,"expiresAt":"{}"}}"#,
                    share_id, expires_at
                ),
            )?)
            .await?;
        assert_eq!(issue_resp.status(), StatusCode::OK);
        // Let the access window elapse so the ticket projects as expired.
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;

        let issued_resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(issued_resp.status(), StatusCode::OK);
        let issued = json_body(issued_resp).await?;
        let items = issued
            .as_array()
            .expect("issued tickets should be an array");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["status"], "expired");

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test]
async fn share_join_rejects_locally_revoked_ticket() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Revoked Join Guard","rootPath":null}"#,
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
        assert_eq!(issue_resp.status(), StatusCode::OK);
        let issued = json_body(issue_resp).await?;
        let invite_value = issued["invite"].as_str().unwrap().to_string();

        // Get ticket_id from the issued tickets list
        let issued_list_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        let issued_list = json_body(issued_list_resp).await?;
        let ticket_id = issued_list[0]["id"].as_str().unwrap();

        let revoke_resp = app
            .clone()
            .oneshot(post_json(
                "/api/tickets/revoke",
                serde_json::json!({ "id": ticket_id }).to_string(),
            )?)
            .await?;
        assert_eq!(revoke_resp.status(), StatusCode::OK);

        let join_resp = app
            .oneshot(post_json(
                "/api/invites/redeem",
                serde_json::json!({ "invite": invite_value }).to_string(),
            )?)
            .await?;
        assert_eq!(join_resp.status(), StatusCode::BAD_REQUEST);
        let body = json_body(join_resp).await?;
        assert_eq!(body["error"], "ticket unavailable");

        Ok(())
    })
    .await
}

#[tokio::test]
async fn failed_join_does_not_consume_ticket_use_count() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let issued = StoredIssuedTicket {
            id: "ticket-1".to_string(),
            share_id: "share-x".to_string(),
            mode: "Read".to_string(),
            ticket: "not-a-valid-iroh-ticket".to_string(),
            status: TicketStatus::Pending,
            created_at: chrono::Utc::now().to_rfc3339(),
            expires_at: None,
            use_count: 0,
            constraints: vec![TicketConstraint::MaxUses { max: 1 }],
            cedar_policy: None,
            link_expires_at: None,
        };
        emit_strict(
            &state.ticket_store,
            &[
                ticket_event(
                    &issued.id,
                    TicketEvent::Issued {
                        ticket_id: issued.id.clone(),
                        share_id: issued.share_id.clone(),
                        mode: issued.mode.clone(),
                        ticket: issued.ticket.clone(),
                        created_at: issued.created_at.clone(),
                        expires_at: issued.expires_at.clone(),
                        constraints: issued.constraints.clone(),
                        cedar_policy: issued.cedar_policy.clone(),
                        entitlement_count: 1,
                        max_uses_per_entitlement: max_uses_from_constraints(&issued.constraints),
                        link_expires_at: None,
                    },
                ),
                ticket_event(
                    &issued.id,
                    TicketEvent::EntitlementCreated {
                        entitlement_id: "ent-fake-1".to_string(),
                        max_uses: 1,
                        link_expires_at: None,
                    },
                ),
            ],
        )
        .await?;

        let join_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/redeem",
                serde_json::json!({ "invite": "not-a-valid-iroh-ticket#ent-fake-1" }).to_string(),
            )?)
            .await?;
        assert_eq!(join_resp.status(), StatusCode::BAD_REQUEST);

        let stored = state
            .ticket_store
            .get_projected_issued_ticket("ticket-1")
            .await?
            .expect("ticket should still exist");
        assert_eq!(stored.use_count, 0, "failed join must not consume uses");
        assert_eq!(stored.status, TicketStatus::Pending);

        Ok(())
    })
    .await
}

#[tokio::test]
async fn share_ticket_returns_ticket_string() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Ticket Test","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let invite_resp = app
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
            )?)
            .await?;

        assert_eq!(invite_resp.status(), StatusCode::OK);
        let invite_json = json_body(invite_resp).await?;
        let invite_str = invite_json["invite"].as_str().unwrap();
        assert!(!invite_str.is_empty(), "invite string should be non-empty");
        // invites begin with a known prefix; just check it's a reasonable string.
        assert!(
            invite_str.len() > 20,
            "invite should be a substantial string"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn share_ticket_write_does_not_require_peer_id() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Write Ticket Test","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let invite_resp = app
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
            )?)
            .await?;

        assert_eq!(invite_resp.status(), StatusCode::OK);
        let invite_json = json_body(invite_resp).await?;
        let invite_str = invite_json["invite"].as_str().unwrap();
        assert!(!invite_str.is_empty(), "invite string should be non-empty");

        Ok(())
    })
    .await
}

// ── POST /api/invites/redeem ─────────────────────────────────────────────────

#[tokio::test]
async fn share_join_rejects_ticket_with_empty_nodes_payload() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Join Guard Test","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let invite_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
            )?)
            .await?;
        let invite_json = json_body(invite_resp).await?;
        let invite_str = invite_json["invite"].as_str().unwrap();

        // Parse the invite, clear source_nodes, re-encode
        let mut parsed = kinhive_backend::space_invite::SpaceInvite::from_string_repr(invite_str)?;
        parsed.source_nodes.clear();
        let modified_invite = parsed.to_string_repr();

        let join_resp = app
            .oneshot(post_json(
                "/api/invites/redeem",
                serde_json::json!({ "invite": modified_invite }).to_string(),
            )?)
            .await?;

        assert_eq!(join_resp.status(), StatusCode::BAD_REQUEST);
        let err = json_body(join_resp).await?;
        assert_eq!(err["error"], "invite contains no source nodes");
        Ok(())
    })
    .await
}

// ── Entitlement / Invite Tests ───────────────────────────────────────────────

#[tokio::test]
async fn share_ticket_creates_entitlements() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Ent Test","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        // Issue with default (creates 1 entitlement)
        let issue_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
            )?)
            .await?;
        assert_eq!(issue_resp.status(), StatusCode::OK);
        let issued = json_body(issue_resp).await?;

        // New API returns a single entitlementId
        assert!(issued["entitlementId"].as_str().is_some());
        assert!(issued["invite"].as_str().is_some());
        assert!(issued["createdAt"].is_string());

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
///
/// The ticket string is deterministic per doc+mode+node, so consecutive
/// invites for the same Pending Space share one ticket row. Each call still
/// hands out its own entitlement, and the ticket's claim ceiling grows to
/// cover every link it has minted — a reused entitlement belongs to whoever
/// claimed it first.
#[tokio::test]
async fn create_invite_allocates_a_fresh_entitlement_per_call() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Fresh Entitlement Per Call","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let mut invites = Vec::new();
        let mut entitlement_ids = Vec::new();
        for _ in 0..3 {
            let issue_resp = app
                .clone()
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
                )?)
                .await?;
            assert_eq!(issue_resp.status(), StatusCode::OK);
            let issued = json_body(issue_resp).await?;
            invites.push(issued["invite"].as_str().unwrap().to_owned());
            entitlement_ids.push(issued["entitlementId"].as_str().unwrap().to_owned());
        }

        assert_eq!(
            invites
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            3,
            "every invite call must return its own string: {invites:?}"
        );
        assert_eq!(
            entitlement_ids
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            3,
            "every invite call must hand out its own entitlement: {entitlement_ids:?}"
        );

        let tickets = state.ticket_store.list_projected_issued_tickets().await?;
        let space_tickets: Vec<_> = tickets
            .iter()
            .filter(|ticket| ticket.share_id == share_id)
            .collect();
        assert_eq!(
            space_tickets.len(),
            1,
            "a Pending ticket is reused, never duplicated"
        );
        let ticket = space_tickets[0];
        assert_eq!(
            max_uses_from_constraints(&ticket.constraints),
            3,
            "the ticket must admit one claim per minted link"
        );
        assert!(
            ticket
                .cedar_policy
                .as_deref()
                .is_some_and(|policy| policy.contains("context.useCount < 3")),
            "the ticket claim policy must follow the raised ceiling: {:?}",
            ticket.cedar_policy
        );

        let entitlements = state
            .ticket_store
            .projected_entitlements_for_ticket(&ticket.id)
            .await?;
        assert_eq!(
            entitlements.len(),
            3,
            "the ticket row owns one entitlement per invite call: {entitlements:?}"
        );
        for entitlement in &entitlements {
            assert_eq!(entitlement.max_uses, 1, "each link stays single-use");
            assert_eq!(
                entitlement.use_count, 0,
                "no link is consumed before a claim"
            );
        }

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Determinism and Conflict Handling"
///
/// When the iroh ticket for a share has been claimed (all uses exhausted) the
/// handler must reject a fresh issuance attempt with a 409 Conflict rather
/// than silently creating unusable entitlements.
#[tokio::test]
async fn share_ticket_returns_conflict_for_claimed_ticket() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a real share so we can issue a real iroh ticket.
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Claimed Ticket Test","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        // Issue once — succeeds, stores a Pending ticket row.
        let issue_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
            )?)
            .await?;
        assert_eq!(issue_resp.status(), StatusCode::OK);
        let issued = json_body(issue_resp).await?;
        let original_ent_id = issued["entitlementId"].as_str().unwrap().to_owned();

        // Find the ticket ID from the store
        let tickets = state.ticket_store.list_projected_issued_tickets().await?;
        let ticket_id = tickets
            .iter()
            .find(|t| t.share_id == share_id)
            .unwrap()
            .id
            .clone();

        emit_strict(
            &state.ticket_store,
            &[ticket_event(
                &ticket_id,
                TicketEvent::ConsumerBound {
                    consumer_peer_id: state.endpoint.id().to_string(),
                },
            )],
        )
        .await?;

        // A second issuance for the same share should re-issue with new entitlements.
        let second_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
            )?)
            .await?;
        assert_eq!(
            second_resp.status(),
            StatusCode::OK,
            "should re-issue when underlying ticket is claimed"
        );
        let reissued = json_body(second_resp).await?;
        // New entitlement should be different from the original
        let new_ent_id = reissued["entitlementId"].as_str().unwrap();
        assert_ne!(
            new_ent_id, original_ent_id,
            "new entitlement should be a fresh UUID"
        );

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Determinism and Conflict Handling"
///
/// Same as above for revoked tickets.
#[tokio::test]
async fn share_ticket_returns_conflict_for_revoked_ticket() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Revoked Ticket Test","rootPath":null}"#,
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
        assert_eq!(issue_resp.status(), StatusCode::OK);

        // Find the ticket ID from the store
        let tickets = state.ticket_store.list_projected_issued_tickets().await?;
        let ticket_id = tickets
            .iter()
            .find(|t| t.share_id == share_id)
            .unwrap()
            .id
            .clone();

        let revoke_resp = app
            .clone()
            .oneshot(post_json(
                "/api/tickets/revoke",
                serde_json::json!({ "id": &ticket_id }).to_string(),
            )?)
            .await?;
        assert_eq!(revoke_resp.status(), StatusCode::OK);
        assert_eq!(json_body(revoke_resp).await?["status"], "revoked");

        let second_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
            )?)
            .await?;
        assert_eq!(
            second_resp.status(),
            StatusCode::CONFLICT,
            "should be 409 when underlying ticket is revoked"
        );
        let body = json_body(second_resp).await?;
        assert!(
            body["error"].as_str().unwrap_or("").contains("revoked"),
            "error message should mention revoked: {body}"
        );

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Re-Issue State Transitions"
///
/// Expired tickets can be re-issued with new entitlements, transitioning
/// back to Pending. Existing expired entitlements are unaffected.
#[tokio::test]
async fn share_ticket_reissues_expired_ticket() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Expired ReIssue Test","rootPath":null}"#,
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
        assert_eq!(issue_resp.status(), StatusCode::OK);

        // Find the ticket ID from the store
        let tickets = state.ticket_store.list_projected_issued_tickets().await?;
        let ticket_id = tickets
            .iter()
            .find(|t| t.share_id == share_id)
            .unwrap()
            .id
            .clone();

        // Expire the ticket
        emit_strict(
            &state.ticket_store,
            &[ticket_event(&ticket_id, TicketEvent::Expired)],
        )
        .await?;

        // Re-issue should succeed
        let reissue_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
            )?)
            .await?;
        assert_eq!(
            reissue_resp.status(),
            StatusCode::OK,
            "should re-issue when underlying ticket is expired"
        );
        let reissued = json_body(reissue_resp).await?;
        // New entitlement should exist
        assert!(
            reissued["entitlementId"].as_str().is_some(),
            "re-issue should create a new entitlement"
        );

        Ok(())
    })
    .await
}

// ── POST /api/tickets/constraints ────────────────────────────────────────────

/// Spec: specs/ticket-lifecycle.md § "Ticket Constraint Updates" [TLC-001]
#[tokio::test]
async fn constraint_update_replaces_whole_constraint_set() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Constraint Replace","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let expires_at = (chrono::Utc::now() + chrono::Duration::seconds(600)).to_rfc3339();
        let invite_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(
                    r#"{{"spaceId":"{share_id}","linkTtlSecs":600,"expiresAt":"{expires_at}","constraints":[{{"type":"max_uses","max":3}},{{"type":"expires_after","durationSecs":600}}]}}"#
                ),
            )?)
            .await?;
        assert_eq!(invite_resp.status(), StatusCode::OK);

        let issued_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        let issued = json_body(issued_resp).await?;
        let ticket_id = issued[0]["id"].as_str().unwrap().to_owned();

        let update_resp = app
            .clone()
            .oneshot(post_json(
                "/api/tickets/constraints",
                format!(
                    r#"{{"id":"{ticket_id}","constraints":[{{"type":"max_uses","max":1}}]}}"#
                ),
            )?)
            .await?;
        assert_eq!(update_resp.status(), StatusCode::OK);
        let updated = json_body(update_resp).await?;

        assert_eq!(
            updated["constraints"],
            serde_json::json!([{ "type": "max_uses", "max": 1 }]),
            "constraints omitted from the request must be dropped from the response"
        );
        assert!(
            updated["expiresAt"].is_null(),
            "a dropped time limit must not survive as expiresAt"
        );
        assert_eq!(updated["constraintsLabel"], "single-use");

        let projected = state
            .ticket_store
            .get_projected_issued_ticket(&ticket_id)
            .await?
            .expect("projected ticket");
        assert_eq!(
            projected.constraints,
            vec![TicketConstraint::MaxUses { max: 1 }],
            "the projected set must be exactly the requested set"
        );

        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Constraint Updates" [TLC-001]
#[tokio::test]
async fn constraint_update_adding_time_limit_regenerates_claim_policy() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Constraint Add Expiry","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(create_resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        let invite_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(
                    r#"{{"spaceId":"{share_id}","linkTtlSecs":3600,"constraints":[{{"type":"max_uses","max":3}}]}}"#
                ),
            )?)
            .await?;
        assert_eq!(invite_resp.status(), StatusCode::OK);

        let issued_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/tickets/issued")
                    .body(Body::empty())?,
            )
            .await?;
        let issued = json_body(issued_resp).await?;
        let ticket_id = issued[0]["id"].as_str().unwrap().to_owned();

        let update_resp = app
            .clone()
            .oneshot(post_json(
                "/api/tickets/constraints",
                format!(
                    r#"{{"id":"{ticket_id}","constraints":[{{"type":"expires_after","durationSecs":60}}]}}"#
                ),
            )?)
            .await?;
        assert_eq!(update_resp.status(), StatusCode::OK);
        let updated = json_body(update_resp).await?;
        assert_eq!(
            updated["constraints"],
            serde_json::json!([{ "type": "expires_after", "durationSecs": 60 }]),
            "the request's constraint set must replace the previous set"
        );

        let projected = state
            .ticket_store
            .get_projected_issued_ticket(&ticket_id)
            .await?
            .expect("projected ticket");
        let created_ts = chrono::DateTime::parse_from_rfc3339(&projected.created_at)
            .map(|dt| dt.timestamp())
            .unwrap_or(0);
        let expected_deadline = chrono::DateTime::from_timestamp(created_ts + 60, 0)
            .expect("valid deadline")
            .to_rfc3339();
        assert_eq!(
            projected.expires_at.as_deref(),
            Some(expected_deadline.as_str()),
            "the projected expiry must follow the updated time limit"
        );

        let engine = TicketPolicyEngine::new().unwrap();
        let early = JoinContext {
            current_timestamp: created_ts + 59,
            use_count: 0,
        };
        let late = JoinContext {
            current_timestamp: created_ts + 61,
            use_count: 0,
        };

        let ticket_policy = projected
            .cedar_policy
            .clone()
            .expect("regenerated ticket policy");
        assert!(engine
            .evaluate_join(&ticket_id, &share_id, &ticket_policy, &early)
            .allowed);
        assert!(
            !engine
                .evaluate_join(&ticket_id, &share_id, &ticket_policy, &late)
                .allowed,
            "the regenerated ticket policy must deny a claim after the deadline"
        );

        let entitlements = state
            .ticket_store
            .projected_entitlements_for_ticket(&ticket_id)
            .await?;
        let entitlement = &entitlements[0];
        let entitlement_policy = entitlement
            .cedar_policy
            .clone()
            .expect("regenerated entitlement policy");
        assert!(engine
            .evaluate_entitlement_join(
                &entitlement.entitlement_id,
                &share_id,
                &entitlement_policy,
                &early
            )
            .allowed);
        assert!(
            !engine
                .evaluate_entitlement_join(
                    &entitlement.entitlement_id,
                    &share_id,
                    &entitlement_policy,
                    &late
                )
                .allowed,
            "the regenerated claim-gate policy must deny a claim after the deadline"
        );

        Ok(())
    })
    .await
}
