mod common;

use axum::body::Body;
use http::{Request, StatusCode};
use kinhive_backend::event_emitter::{emit_strict, peer_event, ticket_event};
use kinhive_backend::ticket_reducer::TicketEvent;
use kinhive_backend::{auth::AuthHook, create_app};
use std::str::FromStr;
use tempfile::tempdir;
use tower::ServiceExt;

use common::support::{json_body, post_json, with_app, with_app_state, with_test_credentials};

/// Spec: specs/authorization.md § "Entitlement Claim Flow" [AUTH-002]
#[tokio::test]
async fn claimed_ticket_rejects_unbound_consumer() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a real share and invite.
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Unbound Reject","rootPath":null}"#,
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
        let invite_json = json_body(invite_resp).await?;
        let invite_str = invite_json["invite"].as_str().unwrap().to_owned();
        let ent_id = invite_json["entitlementId"].as_str().unwrap().to_owned();

        // Find the ticket ID from the store.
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

        // Bind the ticket to a *different* consumer and claim the entitlement.
        emit_strict(
            &state.ticket_store,
            &[
                ticket_event(
                    &ticket_id,
                    TicketEvent::ConsumerBound {
                        consumer_peer_id: "some-other-peer".to_string(),
                    },
                ),
                ticket_event(
                    &ticket_id,
                    TicketEvent::EntitlementClaimed {
                        entitlement_id: ent_id,
                        claimer_node_id: "some-other-peer".to_string(),
                    },
                ),
            ],
        )
        .await?;

        // Now our node (a different peer) tries to redeem the same invite.
        let join_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/redeem",
                serde_json::json!({ "invite": invite_str }).to_string(),
            )?)
            .await?;
        assert_eq!(join_resp.status(), StatusCode::BAD_REQUEST);
        let body = json_body(join_resp).await?;
        assert_eq!(body["error"], "ticket unavailable");

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow" [AUTH-001]
#[tokio::test]
async fn claimed_ticket_allows_bound_consumer_to_rejoin_path() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a real share and invite.
        let create_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Bound Rejoin","rootPath":null}"#,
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
        let invite_json = json_body(invite_resp).await?;
        let invite_str = invite_json["invite"].as_str().unwrap().to_owned();
        let ent_id = invite_json["entitlementId"].as_str().unwrap().to_owned();

        // Find the ticket ID.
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

        // Bind to OUR peer and claim the entitlement so ticket becomes Claimed.
        let consumer_peer_id = state.endpoint.id().to_string();
        emit_strict(
            &state.ticket_store,
            &[
                ticket_event(
                    &ticket_id,
                    TicketEvent::ConsumerBound {
                        consumer_peer_id: consumer_peer_id.clone(),
                    },
                ),
                ticket_event(
                    &ticket_id,
                    TicketEvent::EntitlementClaimed {
                        entitlement_id: ent_id,
                        claimer_node_id: consumer_peer_id.clone(),
                    },
                ),
            ],
        )
        .await?;

        // Redeeming with the bound consumer should succeed (rejoin path).
        let join_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/redeem",
                serde_json::json!({ "invite": invite_str }).to_string(),
            )?)
            .await?;
        assert_eq!(join_resp.status(), StatusCode::OK);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Whitelist and Trust Persistence"
#[tokio::test]
async fn startup_rebuilds_auth_from_peer_events_without_trusted_peer_file() -> anyhow::Result<()> {
    let dir = tempdir()?;
    let peer_id = iroh::SecretKey::from_bytes(&[7u8; 32]).public();

    let store =
        kinhive_backend::ticket_store::SqliteTicketStore::load(dir.path().join("tickets.sqlite3"))
            .await?;
    emit_strict(
        &store,
        &[peer_event(
            peer_id.to_string(),
            kinhive_backend::peer_reducer::PeerEvent::Whitelisted {
                node_id: peer_id.to_string(),
            },
        )],
    )
    .await?;
    drop(store);

    let (app, handles) = create_app(dir.path().to_path_buf(), AuthHook::new()).await?;
    let token: std::sync::Arc<str> = std::sync::Arc::from(
        kinhive_backend::admin_token::load_or_create_admin_token(dir.path())?,
    );
    let app = with_test_credentials(app, token);
    let node_info_resp = app
        .oneshot(
            Request::builder()
                .uri("/api/nodeInfo")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(node_info_resp.status(), StatusCode::OK);

    let node_info = json_body(node_info_resp).await?;
    assert_eq!(node_info["whitelistedPeers"], 1);
    let trust_sidecar_name = format!("trusted_{}", "peers.json");
    assert!(!dir.path().join(trust_sidecar_name).exists());

    handles.close().await;
    Ok(())
}

#[tokio::test]
async fn read_joined_share_rejects_runtime_writes() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, joiner_state, _joiner_dir| async move {
            let create_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Read Runtime Enforcement","rootPath":null}"#,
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
            assert_eq!(invite_resp.status(), StatusCode::OK);
            let invite_json = json_body(invite_resp).await?;
            let invite = invite_json["invite"].as_str().unwrap().to_owned();

            let join_resp = joiner_app
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite }).to_string(),
                )?)
                .await?;
            assert_eq!(join_resp.status(), StatusCode::OK);
            let joined = json_body(join_resp).await?;
            let joined_id = iroh_docs::NamespaceId::from_str(joined["id"].as_str().unwrap())?;

            let doc = joiner_state
                .docs
                .open(joined_id)
                .await?
                .expect("joined doc should exist");
            let author = joiner_state.docs.author_default().await?;

            let write_result = doc
                .set_bytes(author, "test:readonly", b"blocked".to_vec())
                .await;
            assert!(
                write_result.is_err(),
                "read-capability doc should reject runtime writes"
            );

            Ok(())
        })
        .await
    })
    .await
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
///
/// Invites always grant read-only access — write capability requires a separate
/// trust mechanism.  Verify that joining via invite produces a read-only replica.
#[tokio::test]
async fn invite_joined_share_is_read_only() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, joiner_state, _joiner_dir| async move {
            let create_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Invite Read Only","rootPath":null}"#,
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
            assert_eq!(invite_resp.status(), StatusCode::OK);
            let invite_json = json_body(invite_resp).await?;
            let invite = invite_json["invite"].as_str().unwrap().to_owned();

            let join_resp = joiner_app
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite }).to_string(),
                )?)
                .await?;
            assert_eq!(join_resp.status(), StatusCode::OK);
            let joined = json_body(join_resp).await?;
            let joined_id = iroh_docs::NamespaceId::from_str(joined["id"].as_str().unwrap())?;

            let doc = joiner_state
                .docs
                .open(joined_id)
                .await?
                .expect("joined doc should exist");
            let author = joiner_state.docs.author_default().await?;

            // Invite-joined replicas are read-only; writing should fail.
            let write_result = doc
                .set_bytes(author, "test:readonly", b"should-fail".to_vec())
                .await;
            assert!(
                write_result.is_err(),
                "invite joins should produce read-only replicas"
            );

            Ok(())
        })
        .await
    })
    .await
}

/// Spec: specs/authorization.md § "Entitlement Security Properties" [AUTH-014]
#[tokio::test]
async fn share_join_rejects_entitlement_from_different_ticket() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        // Create two shares, each with their own ticket + entitlement.
        let share1_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Share A","rootPath":null}"#,
            )?)
            .await?;
        let share1 = json_body(share1_resp).await?;
        let share1_id = share1["id"].as_str().unwrap().to_owned();

        let share2_resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"Share B","rootPath":null}"#,
            )?)
            .await?;
        let share2 = json_body(share2_resp).await?;
        let share2_id = share2["id"].as_str().unwrap().to_owned();

        // Issue invite for share A
        let invite1_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share1_id),
            )?)
            .await?;
        let invite1 = json_body(invite1_resp).await?;

        // Issue invite for share B
        let invite2_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share2_id),
            )?)
            .await?;
        let invite2 = json_body(invite2_resp).await?;

        // Try to join with share B's invite but substituting share A's entitlement
        let ent_a_id = invite1["entitlementId"].as_str().unwrap();
        let invite_b_str = invite2["invite"].as_str().unwrap();

        // Parse invite B and swap in entitlement A
        let mut parsed_b =
            kinhive_backend::space_invite::SpaceInvite::from_string_repr(invite_b_str)?;
        parsed_b.entitlement_id = ent_a_id.to_string();
        let modified_invite = parsed_b.to_string_repr();

        let join_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/redeem",
                serde_json::json!({ "invite": modified_invite }).to_string(),
            )?)
            .await?;
        let status = join_resp.status();
        let body = json_body(join_resp).await?;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "should reject entitlement from a different ticket: {body}"
        );

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Entitlement Security Properties" [AUTH-014]
#[tokio::test]
async fn share_join_rejects_entitlement_from_different_space_when_ticket_string_differs()
-> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let mut space_ids = Vec::new();
        let mut invites = Vec::new();
        for name in ["Share A", "Share B"] {
            let share = json_body(
                app.clone()
                    .oneshot(post_json(
                        "/api/shareCreate",
                        format!(r#"{{"name":"{name}","rootPath":null}}"#),
                    )?)
                    .await?,
            )
            .await?;
            let space_id = share["id"].as_str().unwrap().to_owned();
            let invite = json_body(
                app.clone()
                    .oneshot(post_json(
                        "/api/invites/create",
                        format!(r#"{{"spaceId":"{space_id}","linkTtlSecs":3600}}"#),
                    )?)
                    .await?,
            )
            .await?;
            space_ids.push(space_id);
            invites.push(invite);
        }

        let mut parsed_b = kinhive_backend::space_invite::SpaceInvite::from_string_repr(
            invites[1]["invite"].as_str().unwrap(),
        )?;
        assert_eq!(parsed_b.space_id, space_ids[1]);
        parsed_b.entitlement_id = invites[0]["entitlementId"].as_str().unwrap().to_owned();
        parsed_b.source_nodes[0]
            .direct_addresses
            .push("192.0.2.1:9".to_owned());

        let join_resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/redeem",
                serde_json::json!({ "invite": parsed_b.to_string_repr() }).to_string(),
            )?)
            .await?;
        let status = join_resp.status();
        let body = json_body(join_resp).await?;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "entitlement of another space must be rejected even when the rebuilt ticket string misses the by-string lookup: {body}"
        );

        Ok(())
    })
    .await
}
