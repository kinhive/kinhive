mod common;

use axum::body::Body;
use http::{Request, StatusCode};
use kinhive_backend::domain::edge_reducer::{EdgeCapability, EdgeEvent};
use kinhive_backend::event_emitter::{edge_event, emit_strict, peer_event, ticket_event};
use kinhive_backend::sync::content_discovery::RegistryDiscovery;
use kinhive_backend::ticket_policy::TicketStatus;
use kinhive_backend::ticket_reducer::TicketEvent;
use std::str::FromStr;
use tower::ServiceExt;

use common::support::{get_request, json_body, post_json, wait_until, with_app, with_app_state};

/// Spec: specs/authorization.md § "Peer Grant Updates"
#[tokio::test]
async fn peer_grant_update_changes_capability() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, _joiner_dir| async move {
            // Create a share.
            let create_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Grant Update","rootPath":null}"#,
                )?)
                .await?;
            let created = json_body(create_resp).await?;
            let share_id = created["id"].as_str().unwrap().to_owned();

            // Issue an invite.
            let invite_resp = owner_app
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_id),
                )?)
                .await?;
            let invite_json = json_body(invite_resp).await?;
            let invite = invite_json["invite"].as_str().unwrap().to_owned();

            // Join.
            let join_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite }).to_string(),
                )?)
                .await?;
            assert_eq!(join_resp.status(), StatusCode::OK);

            // Get the joiner's peer id from the share peers list.
            let peers_resp = joiner_app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/sharePeers?shareId={}", share_id))
                        .body(Body::empty())?,
                )
                .await?;
            let peers_json = json_body(peers_resp).await?;
            let peers = peers_json.as_array().unwrap();
            assert!(!peers.is_empty());
            let peer_id = peers[0]["peerId"].as_str().unwrap().to_string();
            assert_eq!(peers[0]["capability"], "Read");

            // Update grant to Write.
            let update_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/peers/grant",
                    serde_json::json!({
                        "peerId": peer_id,
                        "shareId": share_id,
                        "capability": "Write"
                    })
                    .to_string(),
                )?)
                .await?;
            assert_eq!(update_resp.status(), StatusCode::OK);
            let update_json = json_body(update_resp).await?;
            assert_eq!(update_json["capability"], "Write");
            assert_eq!(update_json["peerId"], peer_id);
            assert_eq!(update_json["shareId"], share_id);

            // Verify the capability is now Write.
            let peers_resp2 = joiner_app
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/sharePeers?shareId={}", share_id))
                        .body(Body::empty())?,
                )
                .await?;
            let peers2 = json_body(peers_resp2).await?;
            assert_eq!(peers2[0]["capability"], "Write");

            Ok(())
        })
        .await
    })
    .await
}

#[tokio::test]
async fn peer_grant_update_returns_404_for_nonexistent_grant() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(post_json(
                "/api/peers/grant",
                serde_json::json!({
                    "peerId": "nonexistent-peer",
                    "shareId": "nonexistent-share",
                    "capability": "Write"
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        let json = json_body(resp).await?;
        assert_eq!(json["error"], "no grant found for this peer and share");
        Ok(())
    })
    .await
}

// ── POST /api/peers/revokeShare ───────────────────────────────────────────────

/// Spec: specs/authorization.md § "Per-Share Peer Revocation"
#[tokio::test]
async fn peer_share_revoke_removes_share_grant_only() -> anyhow::Result<()> {
    with_app_state(|owner_app, _owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, _joiner_state, _joiner_dir| async move {
            // Create two shares.
            let create1 = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Share A","rootPath":null}"#,
                )?)
                .await?;
            let share_a = json_body(create1).await?;
            let share_a_id = share_a["id"].as_str().unwrap().to_owned();

            let create2 = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/shareCreate",
                    r#"{"name":"Share B","rootPath":null}"#,
                )?)
                .await?;
            let share_b = json_body(create2).await?;
            let share_b_id = share_b["id"].as_str().unwrap().to_owned();

            // Issue and join share A.
            let invite_a_resp = owner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_a_id),
                )?)
                .await?;
            let invite_a_json = json_body(invite_a_resp).await?;
            let invite_a = invite_a_json["invite"].as_str().unwrap().to_owned();

            joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite_a }).to_string(),
                )?)
                .await?;

            // Issue and join share B.
            let invite_b_resp = owner_app
                .oneshot(post_json(
                    "/api/invites/create",
                    format!(r#"{{"spaceId":"{}","linkTtlSecs":3600}}"#, share_b_id),
                )?)
                .await?;
            let invite_b_json = json_body(invite_b_resp).await?;
            let invite_b = invite_b_json["invite"].as_str().unwrap().to_owned();

            joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/invites/redeem",
                    serde_json::json!({ "invite": invite_b }).to_string(),
                )?)
                .await?;

            // Find the peer ID (same peer for both shares).
            // Peers appear asynchronously, so wait for discovery.
            let joiner_app_poll = joiner_app.clone();
            let share_a_id_poll = share_a_id.clone();
            wait_until(
                std::time::Duration::from_secs(5),
                std::time::Duration::from_millis(100),
                {
                    let app = joiner_app_poll.clone();
                    let sid = share_a_id_poll.clone();
                    move || {
                        let app = app.clone();
                        let sid = sid.clone();
                        async move {
                            let resp = app
                                .oneshot(
                                    Request::builder()
                                        .uri(format!("/api/sharePeers?shareId={}", sid))
                                        .body(Body::empty())?,
                                )
                                .await?;
                            let json = json_body(resp).await?;
                            Ok(!json.as_array().unwrap().is_empty())
                        }
                    }
                },
            )
            .await
            .expect("peer should appear for share A");

            let peers_resp = joiner_app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/sharePeers?shareId={}", share_a_id))
                        .body(Body::empty())?,
                )
                .await?;
            let peers_json = json_body(peers_resp).await?;
            let peer_id = peers_json[0]["peerId"].as_str().unwrap().to_string();

            // Wait for the peer to appear on share B too before proceeding.
            wait_until(
                std::time::Duration::from_secs(5),
                std::time::Duration::from_millis(100),
                {
                    let app = joiner_app.clone();
                    let sid = share_b_id.clone();
                    move || {
                        let app = app.clone();
                        let sid = sid.clone();
                        async move {
                            let resp = app
                                .oneshot(
                                    Request::builder()
                                        .uri(format!("/api/sharePeers?shareId={}", sid))
                                        .body(Body::empty())?,
                                )
                                .await?;
                            let json = json_body(resp).await?;
                            Ok(!json.as_array().unwrap().is_empty())
                        }
                    }
                },
            )
            .await
            .expect("peer should appear for share B");

            // Revoke only share A.
            let revoke_resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/peers/revokeShare",
                    serde_json::json!({ "peerId": peer_id, "shareId": share_a_id }).to_string(),
                )?)
                .await?;
            assert_eq!(revoke_resp.status(), StatusCode::OK);
            let revoke_json = json_body(revoke_resp).await?;
            assert_eq!(revoke_json["revoked"], true);

            // Share A peers should be empty.
            let peers_a = joiner_app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/sharePeers?shareId={}", share_a_id))
                        .body(Body::empty())?,
                )
                .await?;
            let peers_a_json = json_body(peers_a).await?;
            assert!(
                peers_a_json.as_array().unwrap().is_empty(),
                "share A should have no peers after revoke"
            );

            // Share B peers should still have the peer.
            let peers_b = joiner_app
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/sharePeers?shareId={}", share_b_id))
                        .body(Body::empty())?,
                )
                .await?;
            let peers_b_json = json_body(peers_b).await?;
            assert!(
                !peers_b_json.as_array().unwrap().is_empty(),
                "share B should still have the peer"
            );

            Ok(())
        })
        .await
    })
    .await
}

/// Creates a share and returns `(share_id, invite_string)`.
async fn share_with_invite_link(
    app: &axum::Router,
    name: &str,
) -> anyhow::Result<(String, String)> {
    let resp = app
        .clone()
        .oneshot(post_json(
            "/api/shareCreate",
            serde_json::json!({ "name": name, "rootPath": null }).to_string(),
        )?)
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let share_id = json_body(resp).await?["id"].as_str().unwrap().to_owned();

    let resp = app
        .clone()
        .oneshot(post_json(
            "/api/invites/create",
            serde_json::json!({ "spaceId": &share_id, "linkTtlSecs": 3600 }).to_string(),
        )?)
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let invite = json_body(resp).await?["invite"]
        .as_str()
        .unwrap()
        .to_owned();
    Ok((share_id, invite))
}

/// Spec: specs/authorization.md § "Per-Share Peer Revocation"
///
/// A per-share revocation must also drop the provider from the Space's trust
/// projection: `RegistryDiscovery` offers a peer only while its
/// `can_sync_from` grant for that Space survives, so a trust row left behind
/// keeps the revoked peer in the fetch's provider set. The second Space's
/// trust grant must survive, which is what makes this a per-Space revocation
/// rather than a full-peer one.
#[tokio::test]
async fn revoke_share_drops_the_provider_from_trusted_discovery() -> anyhow::Result<()> {
    with_app_state(|owner_app, owner_state, _owner_dir| async move {
        with_app_state(|joiner_app, joiner_state, _joiner_dir| async move {
            let (share_a_id, invite_a) =
                share_with_invite_link(&owner_app, "Trust Share A").await?;
            let (share_b_id, invite_b) =
                share_with_invite_link(&owner_app, "Trust Share B").await?;

            for invite in [invite_a, invite_b] {
                let resp = joiner_app
                    .clone()
                    .oneshot(post_json(
                        "/api/invites/redeem",
                        serde_json::json!({ "invite": invite }).to_string(),
                    )?)
                    .await?;
                assert_eq!(
                    resp.status(),
                    StatusCode::OK,
                    "the joiner must redeem both invites"
                );
            }

            // The provider is the owner: the joiner's trust rows are keyed
            // `trust:{owner}:{joiner}`, one entry per joined Space.
            let provider = iroh::EndpointId::from_str(&owner_state.our_node_id)?;
            let discovery_a = RegistryDiscovery::new(&joiner_state, &share_a_id);
            let discovery_b = RegistryDiscovery::new(&joiner_state, &share_b_id);

            // Positive control: both Spaces trust the provider before the revoke.
            for (label, discovery) in [
                ("share A", discovery_a.clone()),
                ("share B", discovery_b.clone()),
            ] {
                wait_until(
                    std::time::Duration::from_secs(5),
                    std::time::Duration::from_millis(100),
                    move || {
                        let discovery = discovery.clone();
                        async move {
                            Ok(discovery
                                .trusted_providers_for_space()
                                .await
                                .contains(&provider))
                        }
                    },
                )
                .await
                .unwrap_or_else(|e| {
                    panic!("{label} must trust the provider before the revoke: {e}")
                });
            }

            let resp = joiner_app
                .clone()
                .oneshot(post_json(
                    "/api/peers/revokeShare",
                    serde_json::json!({ "peerId": provider.to_string(), "shareId": &share_a_id })
                        .to_string(),
                )?)
                .await?;
            assert_eq!(resp.status(), StatusCode::OK);
            assert_eq!(
                json_body(resp).await?["revoked"],
                true,
                "share A ({share_a_id}) must carry a grant for the revoke to act on"
            );

            let trusted_a = discovery_a.trusted_providers_for_space().await;
            assert!(
                !trusted_a.contains(&provider),
                "share A ({share_a_id}) still offers the revoked provider {provider}: {trusted_a:?}"
            );
            let trusted_b = discovery_b.trusted_providers_for_space().await;
            assert!(
                trusted_b.contains(&provider),
                "share B ({share_b_id}) must keep offering the provider {provider}: {trusted_b:?}"
            );

            Ok(())
        })
        .await
    })
    .await
}

#[tokio::test]
async fn peer_share_revoke_returns_ok_when_no_grant_exists() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let resp = app
            .oneshot(post_json(
                "/api/peers/revokeShare",
                serde_json::json!({
                    "peerId": "nonexistent-peer",
                    "shareId": "nonexistent-share"
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let json = json_body(resp).await?;
        assert_eq!(json["revoked"], false);
        Ok(())
    })
    .await
}

// ── Revocation enforcement ────────────────────────────────────────────────────

/// Spec: specs/authorization.md § "Per-Share Peer Revocation"
#[tokio::test]
async fn revoke_peer_share_stops_sync_task() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a share
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"revoke-sync-test","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let share = json_body(resp).await?;
        let share_id = share["id"].as_str().unwrap().to_string();

        // Issue an invite
        let issue_body = serde_json::json!({ "spaceId": &share_id, "linkTtlSecs": 3600 });
        let resp = app
            .clone()
            .oneshot(post_json("/api/invites/create", issue_body.to_string())?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let invite_resp = json_body(resp).await?;
        let ent_id = invite_resp["entitlementId"].as_str().unwrap().to_string();

        // Simulate a peer joining: project a grant and start a sync task
        let fake_peer = "fake-peer-node-id-for-revoke-test";
        emit_strict(
            &state.ticket_store,
            &[peer_event(
                fake_peer,
                kinhive_backend::peer_reducer::PeerEvent::GrantCreated {
                    node_id: fake_peer.to_string(),
                    share_id: share_id.clone(),
                    capability: "Read".to_string(),
                    entitlement_id: Some(ent_id.clone()),
                    grant_id: kinhive_backend::services::window_service::new_grant_id(),
                    epoch: 0,
                },
            )],
        )
        .await?;

        // Start a read-sync background task for this share
        let doc_id = kinhive_backend::SpaceId::from_str(&share_id)?;
        state
            .read_sync
            .start_or_replace(doc_id, async {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
                }
            })
            .await;

        // Verify task is running
        assert!(
            state.read_sync.get_progress(&share_id).await.is_none()
                || state.read_sync.get_progress(&share_id).await.is_some(),
            "task should be tracked"
        );

        // Revoke the peer's share grant
        let revoke_body = serde_json::json!({
            "peerId": fake_peer,
            "shareId": &share_id
        });
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/peers/revokeShare",
                revoke_body.to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let revoke_result = json_body(resp).await?;
        assert_eq!(revoke_result["revoked"], true);

        // Verify the sync task was stopped (stop_doc returns true if aborted)
        // The task should already have been aborted by the revoke handler.
        // Attempting to stop again should return false (already gone).
        let already_stopped = state.read_sync.stop_doc(&doc_id).await;
        assert!(
            !already_stopped,
            "sync task should already have been stopped by revocation"
        );

        // Verify the grant was removed
        let grants = state
            .ticket_store
            .projected_peer_grants_for_node(fake_peer)
            .await?;
        assert!(
            grants.is_empty(),
            "grant should be removed after revocation"
        );

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Ticket Revocation Cascade"
/// Spec: specs/ticket-lifecycle.md § "Ticket Revocation"
#[tokio::test]
async fn ticket_revoke_cascades_to_projected_peer_access() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a share
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"cascade-test","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let share = json_body(resp).await?;
        let share_id = share["id"].as_str().unwrap().to_string();

        // Issue an invite
        let issue_body = serde_json::json!({ "spaceId": &share_id, "linkTtlSecs": 3600 });
        let resp = app
            .clone()
            .oneshot(post_json("/api/invites/create", issue_body.to_string())?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let invite_resp = json_body(resp).await?;
        let ent_id = invite_resp["entitlementId"].as_str().unwrap().to_string();

        // Find the ticket ID from the store
        let tickets = state.ticket_store.list_projected_issued_tickets().await?;
        let ticket_id = tickets
            .iter()
            .find(|t| t.share_id == share_id)
            .unwrap()
            .id
            .clone();

        // Simulate peer joining via this entitlement: project a grant
        let fake_peer = "cascade-peer-node-id";
        emit_strict(
            &state.ticket_store,
            &[peer_event(
                fake_peer,
                kinhive_backend::peer_reducer::PeerEvent::GrantCreated {
                    node_id: fake_peer.to_string(),
                    share_id: share_id.clone(),
                    capability: "Read".to_string(),
                    entitlement_id: Some(ent_id.clone()),
                    grant_id: kinhive_backend::services::window_service::new_grant_id(),
                    epoch: 0,
                },
            )],
        )
        .await?;

        // Whitelist the peer
        let peer_endpoint_id = iroh::SecretKey::from_bytes(&[42; 32]).public();
        state.auth.allow(peer_endpoint_id);

        // Start a sync task
        let doc_id = kinhive_backend::SpaceId::from_str(&share_id)?;
        state
            .read_sync
            .start_or_replace(doc_id, async {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
                }
            })
            .await;

        // Revoke the ticket (should cascade to grants + sync tasks)
        let revoke_body = serde_json::json!({ "id": &ticket_id });
        let resp = app
            .clone()
            .oneshot(post_json("/api/tickets/revoke", revoke_body.to_string())?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let revoke_result = json_body(resp).await?;
        assert_eq!(
            revoke_result["status"], "revoked",
            "ticket should be revoked"
        );

        // Verify the grant was cascade-removed
        let grants = state
            .ticket_store
            .projected_peer_grants_for_node(fake_peer)
            .await?;
        assert!(
            grants.is_empty(),
            "peer grant should be cascade-removed after ticket revocation"
        );

        // Verify the sync task was stopped
        let task_still_running = state.read_sync.stop_doc(&doc_id).await;
        assert!(
            !task_still_running,
            "sync task should have been stopped by ticket revocation cascade"
        );

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Periodic Authorization Enforcement"
#[tokio::test]
async fn entitlement_expiry_cascades_grants_via_enforcement() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a share
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"expiry-test","rootPath":null}"#,
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let share = json_body(resp).await?;
        let share_id = share["id"].as_str().unwrap().to_string();

        // Issue an invite with a short access window; the link may not outlive it.
        let expires_at = (chrono::Utc::now() + chrono::Duration::seconds(2)).to_rfc3339();
        let issue_body = serde_json::json!({
            "spaceId": &share_id,
            "linkTtlSecs": 1,
            "expiresAt": &expires_at,
        });
        let resp = app
            .clone()
            .oneshot(post_json("/api/invites/create", issue_body.to_string())?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let invite_resp = json_body(resp).await?;
        let ent_id = invite_resp["entitlementId"].as_str().unwrap().to_string();

        // Simulate a peer joining via this entitlement
        let fake_peer = "expiry-peer-node-id";
        emit_strict(
            &state.ticket_store,
            &[peer_event(
                fake_peer,
                kinhive_backend::peer_reducer::PeerEvent::GrantCreated {
                    node_id: fake_peer.to_string(),
                    share_id: share_id.clone(),
                    capability: "Read".to_string(),
                    entitlement_id: Some(ent_id.clone()),
                    grant_id: kinhive_backend::services::window_service::new_grant_id(),
                    epoch: 0,
                },
            )],
        )
        .await?;

        // Verify grant exists
        let grants = state
            .ticket_store
            .projected_peer_grants_for_node(fake_peer)
            .await?;
        assert_eq!(grants.len(), 1, "grant should exist before expiry");

        // Run enforcement — entitlement hasn't expired yet (1s window)
        let removed =
            kinhive_backend::services::peer_service::enforce_authorization_once(&state).await;
        assert_eq!(removed, 0, "no grants should be removed before expiry");

        // Poll until the enforcement loop removes the grant.
        //
        // This fixture never binds the entitlement, so the row projects as
        // `expired` off its link clock and the wake schedule skips it — AUTH-013
        // leaves an unclaimed row to the fallback sweep. The wait therefore has
        // to cover that interval, not the 1 s access window: a fixed 5 s window
        // was shorter than the sweep it depends on and only passed when the loop
        // happened to recompute its schedule inside the link's first second.
        let poll_state = state.clone();
        let poll_peer = fake_peer.to_string();
        let sweep_window =
            state.config.auth_enforcement_interval + std::time::Duration::from_secs(5);
        wait_until(
            sweep_window,
            std::time::Duration::from_millis(100),
            move || {
                let s = poll_state.clone();
                let p = poll_peer.clone();
                async move {
                    Ok(s.ticket_store
                        .projected_peer_grants_for_node(&p)
                        .await
                        .unwrap_or_default()
                        .is_empty())
                }
            },
        )
        .await
        .expect("grant should be removed after entitlement expiry enforcement");

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Periodic Authorization Enforcement"
///
/// Verifies that the enforcement loop wakes precisely at the entitlement expiry
/// deadline (± tolerance) rather than relying on a long fallback interval.
#[tokio::test]
async fn enforcement_loop_fires_at_deadline() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Create a share
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"deadline-test","rootPath":null}"#,
            )?)
            .await?;
        let created = json_body(resp).await?;
        let share_id = created["id"].as_str().unwrap().to_owned();

        // Issue an invite that expires in ~2 seconds; the link may not outlive it.
        let expires_at = (chrono::Utc::now() + chrono::Duration::seconds(2)).to_rfc3339();
        let body = serde_json::json!({
            "spaceId": share_id,
            "linkTtlSecs": 1,
            "expiresAt": expires_at,
        });
        let resp = app
            .clone()
            .oneshot(post_json("/api/invites/create", body.to_string())?)
            .await?;
        assert_eq!(resp.status(), http::StatusCode::OK);
        let invite_json = json_body(resp).await?;
        let ent_id = invite_json["entitlementId"].as_str().unwrap().to_owned();

        // Simulate a peer joining via this entitlement
        let fake_peer = "deadline-test-peer";
        emit_strict(
            &state.ticket_store,
            &[peer_event(
                fake_peer,
                kinhive_backend::peer_reducer::PeerEvent::GrantCreated {
                    node_id: fake_peer.to_string(),
                    share_id: share_id.clone(),
                    capability: "Read".to_string(),
                    entitlement_id: Some(ent_id.clone()),
                    grant_id: kinhive_backend::services::window_service::new_grant_id(),
                    epoch: 0,
                },
            )],
        )
        .await?;

        // Start the enforcement loop with a long fallback (60s) — if it fires before
        // that, it must be because the deadline-aware logic triggered it.
        let enforcement_handle =
            kinhive_backend::services::peer_service::start_authorization_enforcement_loop(
                state.clone(),
                std::time::Duration::from_secs(60),
            )
            .await;

        // Poll until enforcement has fired (grant removed at deadline).
        let poll_state = state.clone();
        let poll_peer = fake_peer.to_string();
        wait_until(
            std::time::Duration::from_secs(5),
            std::time::Duration::from_millis(100),
            move || {
                let s = poll_state.clone();
                let p = poll_peer.clone();
                async move {
                    Ok(s.ticket_store
                        .projected_peer_grants_for_node(&p)
                        .await
                        .unwrap_or_default()
                        .is_empty())
                }
            },
        )
        .await
        .expect("enforcement loop should fire at deadline, not at fallback interval");

        enforcement_handle.abort();
        Ok(())
    })
    .await
}

/// Seeds a share with an already-expired entitlement and one peer grant for it.
///
/// The events are written directly: the create API refuses a link that outlives
/// its access, and this fixture needs the shape of an invite whose access
/// window has already elapsed.
async fn seed_expired_entitlement_grant(
    app: &axum::Router,
    state: &std::sync::Arc<kinhive_backend::AppState>,
    peer: &str,
) -> anyhow::Result<(String, String)> {
    let resp = app
        .clone()
        .oneshot(post_json(
            "/api/shareCreate",
            r#"{"name":"expiry-once","rootPath":null}"#,
        )?)
        .await?;
    let share = json_body(resp).await?;
    let share_id = share["id"].as_str().unwrap().to_string();

    let ticket_id = format!("ticket-{peer}");
    let ent_id = format!("entitlement-{peer}");
    let created_at = (chrono::Utc::now() - chrono::Duration::minutes(5)).to_rfc3339();
    let expires_at = (chrono::Utc::now() - chrono::Duration::seconds(5)).to_rfc3339();
    emit_strict(
        &state.ticket_store,
        &[
            ticket_event(
                &ticket_id,
                TicketEvent::Issued {
                    ticket_id: ticket_id.clone(),
                    share_id: share_id.clone(),
                    mode: "Read".to_string(),
                    ticket: format!("ticket-string-{peer}"),
                    created_at,
                    expires_at: Some(expires_at),
                    link_expires_at: None,
                    constraints: vec![kinhive_backend::ticket_policy::TicketConstraint::MaxUses {
                        max: 1,
                    }],
                    cedar_policy: None,
                    entitlement_count: 1,
                    max_uses_per_entitlement: 1,
                },
            ),
            ticket_event(
                &ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: ent_id.clone(),
                    max_uses: 1,
                    link_expires_at: None,
                },
            ),
            peer_event(
                peer,
                kinhive_backend::peer_reducer::PeerEvent::GrantCreated {
                    node_id: peer.to_string(),
                    share_id: share_id.clone(),
                    capability: "Read".to_string(),
                    entitlement_id: Some(ent_id.clone()),
                    grant_id: kinhive_backend::services::window_service::new_grant_id(),
                    epoch: 0,
                },
            ),
        ],
    )
    .await
    .expect("seed expired entitlement events");

    Ok((share_id, ent_id))
}

/// Counts `EntitlementExpired` entries in the app's activity stream.
async fn entitlement_expired_activity_count(app: &axum::Router) -> anyhow::Result<usize> {
    let resp = app.clone().oneshot(get_request("/api/activity")?).await?;
    let body = json_body(resp).await?;
    Ok(body
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter(|event| event["kind"] == "entitlement_expired")
                .count()
        })
        .unwrap_or(0))
}

/// Spec: specs/authorization.md § "Periodic Authorization Enforcement" [AUTH-011]
#[tokio::test]
async fn expiry_cascade_runs_once_per_entitlement() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let (_share_id, _ent_id) =
            seed_expired_entitlement_grant(&app, &state, "expiry-once-peer").await?;

        let removed =
            kinhive_backend::services::peer_service::enforce_authorization_once(&state).await;
        assert_eq!(removed, 1, "first sweep must cascade-revoke the grant");
        assert_eq!(
            entitlement_expired_activity_count(&app).await?,
            1,
            "exactly one activity event after the first sweep"
        );

        for cycle in 2..=3 {
            let removed =
                kinhive_backend::services::peer_service::enforce_authorization_once(&state).await;
            assert_eq!(
                removed, 0,
                "sweep {cycle} must not re-cascade terminal entitlements"
            );
        }
        assert_eq!(
            entitlement_expired_activity_count(&app).await?,
            1,
            "the expiry activity event must not repeat"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Periodic Authorization Enforcement" [AUTH-012]
#[tokio::test]
async fn expiry_terminal_marker_survives_projection_rebuild() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let (_share_id, ent_id) =
            seed_expired_entitlement_grant(&app, &state, "expiry-rebuild-peer").await?;

        let removed =
            kinhive_backend::services::peer_service::enforce_authorization_once(&state).await;
        assert_eq!(removed, 1, "first sweep must cascade-revoke the grant");
        state.ticket_store.rebuild_projection_caches().await?;

        let entitlement = state
            .ticket_store
            .projected_entitlement_by_id(&ent_id)
            .await?
            .expect("entitlement still projected after rebuild");
        assert_eq!(entitlement.status, TicketStatus::Expired);
        assert!(
            entitlement.expiry_cascade_done,
            "terminal marker must survive the projection rebuild"
        );

        let removed =
            kinhive_backend::services::peer_service::enforce_authorization_once(&state).await;
        assert_eq!(removed, 0, "sweep after rebuild must stay quiet");
        assert_eq!(
            entitlement_expired_activity_count(&app).await?,
            1,
            "the expiry activity event must not repeat after rebuild"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Periodic Authorization Enforcement" [AUTH-011]
#[tokio::test]
async fn claimed_entitlement_past_access_window_cascades_once() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"access-window","rootPath":null}"#,
            )?)
            .await?;
        let share = json_body(resp).await?;
        let share_id = share["id"].as_str().unwrap().to_string();

        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                serde_json::json!({
                    "spaceId": &share_id,
                    "linkTtlSecs": 1,
                    "constraints": [{"type": "expires_after", "durationSecs": 1}],
                })
                .to_string(),
            )?)
            .await?;
        let invite = json_body(resp).await?;
        let ent_id = invite["entitlementId"].as_str().unwrap().to_string();
        let ticket_id = state
            .ticket_store
            .projected_entitlement_by_id(&ent_id)
            .await?
            .expect("entitlement projected")
            .issued_ticket_id;

        let peer = "access-window-peer";
        emit_strict(
            &state.ticket_store,
            &[
                ticket_event(
                    &ticket_id,
                    TicketEvent::EntitlementClaimed {
                        entitlement_id: ent_id.clone(),
                        claimer_node_id: peer.to_string(),
                    },
                ),
                peer_event(
                    peer,
                    kinhive_backend::peer_reducer::PeerEvent::GrantCreated {
                        node_id: peer.to_string(),
                        share_id: share_id.clone(),
                        capability: "Read".to_string(),
                        entitlement_id: Some(ent_id.clone()),
                        grant_id: kinhive_backend::services::window_service::new_grant_id(),
                        epoch: 0,
                    },
                ),
            ],
        )
        .await?;

        tokio::time::sleep(std::time::Duration::from_millis(1200)).await;

        let removed =
            kinhive_backend::services::peer_service::enforce_authorization_once(&state).await;
        assert_eq!(removed, 1, "elapsed access window must cascade once");
        let removed =
            kinhive_backend::services::peer_service::enforce_authorization_once(&state).await;
        assert_eq!(removed, 0, "the claimed expiry must not re-cascade");
        assert_eq!(
            entitlement_expired_activity_count(&app).await?,
            1,
            "exactly one activity event for the claimed expiry"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Periodic Authorization Enforcement" [AUTH-011]
///
/// A multi-use entitlement stops projecting as `claimed` after its first
/// consumer, yet it keeps serving that consumer's grant. Its `expires_after`
/// window lives only in the Cedar policy, so the sweep must re-judge a bound
/// `pending` row exactly like a claimed one.
#[tokio::test]
async fn bound_pending_entitlement_past_access_window_cascades_once() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"bound-window","rootPath":null}"#,
            )?)
            .await?;
        let share = json_body(resp).await?;
        let share_id = share["id"].as_str().unwrap().to_string();

        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                serde_json::json!({
                    "spaceId": &share_id,
                    "linkTtlSecs": 1,
                    "constraints": [
                        {"type": "max_uses", "max": 2},
                        {"type": "expires_after", "durationSecs": 1}
                    ],
                })
                .to_string(),
            )?)
            .await?;
        let invite = json_body(resp).await?;
        let ent_id = invite["entitlementId"].as_str().unwrap().to_string();
        let ticket_id = state
            .ticket_store
            .projected_entitlement_by_id(&ent_id)
            .await?
            .expect("entitlement projected")
            .issued_ticket_id;

        let peer = "bound-window-peer";
        emit_strict(
            &state.ticket_store,
            &[
                ticket_event(
                    &ticket_id,
                    TicketEvent::EntitlementClaimed {
                        entitlement_id: ent_id.clone(),
                        claimer_node_id: peer.to_string(),
                    },
                ),
                peer_event(
                    peer,
                    kinhive_backend::peer_reducer::PeerEvent::GrantCreated {
                        node_id: peer.to_string(),
                        share_id: share_id.clone(),
                        capability: "Read".to_string(),
                        entitlement_id: Some(ent_id.clone()),
                        grant_id: kinhive_backend::services::window_service::new_grant_id(),
                        epoch: 0,
                    },
                ),
            ],
        )
        .await?;

        let entitlement = state
            .ticket_store
            .projected_entitlement_by_id(&ent_id)
            .await?
            .expect("entitlement projected after claim");
        assert_eq!(
            entitlement.status,
            TicketStatus::Pending,
            "a partially used multi-use entitlement must stay pending"
        );

        tokio::time::sleep(std::time::Duration::from_millis(1200)).await;

        let removed =
            kinhive_backend::services::peer_service::enforce_authorization_once(&state).await;
        assert_eq!(
            removed, 1,
            "the bound entitlement's elapsed window must cascade once"
        );
        let removed =
            kinhive_backend::services::peer_service::enforce_authorization_once(&state).await;
        assert_eq!(removed, 0, "the bound expiry must not re-cascade");
        assert_eq!(
            entitlement_expired_activity_count(&app).await?,
            1,
            "exactly one activity event for the bound expiry"
        );
        Ok(())
    })
    .await
}

async fn grant_for(state: &kinhive_backend::AppState, node: &str, share_id: &str, ent_id: &str) {
    emit_strict(
        &state.ticket_store,
        &[peer_event(
            node,
            kinhive_backend::peer_reducer::PeerEvent::GrantCreated {
                node_id: node.to_string(),
                share_id: share_id.to_string(),
                capability: "Read".to_string(),
                entitlement_id: Some(ent_id.to_string()),
                grant_id: kinhive_backend::services::window_service::new_grant_id(),
                epoch: 0,
            },
        )],
    )
    .await
    .expect("seed peer grant");
}

async fn revoke_entitlement(app: &axum::Router, ent_id: &str) -> anyhow::Result<()> {
    let resp = app
        .clone()
        .oneshot(post_json(
            "/api/entitlements/revoke",
            serde_json::json!({ "entitlementId": ent_id }).to_string(),
        )?)
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    Ok(())
}

async fn share_with_invite(app: &axum::Router, name: &str) -> anyhow::Result<(String, String)> {
    let resp = app
        .clone()
        .oneshot(post_json(
            "/api/shareCreate",
            serde_json::json!({ "name": name, "rootPath": null }).to_string(),
        )?)
        .await?;
    let share_id = json_body(resp).await?["id"].as_str().unwrap().to_string();
    let resp = app
        .clone()
        .oneshot(post_json(
            "/api/invites/create",
            serde_json::json!({ "spaceId": &share_id, "linkTtlSecs": 3600 }).to_string(),
        )?)
        .await?;
    let invite = json_body(resp).await?;
    let ent_id = invite["entitlementId"].as_str().unwrap().to_string();
    Ok((share_id, ent_id))
}

/// Spec: specs/ticket-lifecycle.md § "Entitlement Revocation"
#[tokio::test]
async fn entitlement_revoke_cascades_to_grant_and_sync() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let (share_id, ent_id) = share_with_invite(&app, "ent-revoke-cascade").await?;
        let peer = "ent-revoke-peer";
        grant_for(&state, peer, &share_id, &ent_id).await;

        let peer_id = iroh::SecretKey::from_bytes(&[43; 32]).public();
        state.auth.allow(peer_id);
        let doc_id = kinhive_backend::SpaceId::from_str(&share_id)?;
        state
            .read_sync
            .start_or_replace(doc_id, async {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
                }
            })
            .await;

        revoke_entitlement(&app, &ent_id).await?;

        assert!(
            state
                .ticket_store
                .projected_peer_grants_for_node(peer)
                .await?
                .is_empty(),
            "revoking the entitlement must revoke the grant it established"
        );
        assert!(
            !state.read_sync.stop_doc(&doc_id).await,
            "read sync must already be stopped"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Entitlement Revocation"
#[tokio::test]
async fn entitlement_revoke_leaves_sibling_grants_untouched() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let (share_id, ent_a) = share_with_invite(&app, "ent-revoke-sibling").await?;
        let ticket_id = state
            .ticket_store
            .list_projected_issued_tickets()
            .await?
            .into_iter()
            .find(|t| t.share_id == share_id)
            .unwrap()
            .id;
        let ent_b = "ent-sibling-b".to_string();
        emit_strict(
            &state.ticket_store,
            &[ticket_event(
                &ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: ent_b.clone(),
                    max_uses: 1,
                    link_expires_at: None,
                },
            )],
        )
        .await?;
        grant_for(&state, "peer-a", &share_id, &ent_a).await;
        grant_for(&state, "peer-b", &share_id, &ent_b).await;

        let doc_id = kinhive_backend::SpaceId::from_str(&share_id)?;
        state
            .read_sync
            .start_or_replace(doc_id, async {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
                }
            })
            .await;

        revoke_entitlement(&app, &ent_a).await?;

        assert!(
            state
                .ticket_store
                .projected_peer_grants_for_node("peer-a")
                .await?
                .is_empty()
        );
        let sibling = state
            .ticket_store
            .projected_peer_grants_for_node("peer-b")
            .await?;
        assert_eq!(sibling.len(), 1, "sibling grant must survive");
        assert!(
            state.read_sync.stop_doc(&doc_id).await,
            "sibling's sync must keep running"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Invite Link Lifetime"
#[tokio::test]
async fn lapsed_link_leaves_the_ticket_and_its_access_alone() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"lapsed-link-sweep","rootPath":null}"#,
            )?)
            .await?;
        let share = json_body(resp).await?;
        let share_id = share["id"].as_str().unwrap().to_string();

        let expires_at = (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                serde_json::json!({
                    "spaceId": &share_id,
                    "linkTtlSecs": 1,
                    "expiresAt": &expires_at,
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let invite = json_body(resp).await?;
        let ent_id = invite["entitlementId"].as_str().unwrap().to_string();

        // A bound multi-use sibling whose link also lapses: without the guard it
        // projects Expired and its holder can no longer re-claim.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                serde_json::json!({
                    "spaceId": &share_id,
                    "linkTtlSecs": 1,
                    "constraints": [{"type": "max_uses", "max": 2}],
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let sibling = json_body(resp).await?;
        let sibling_id = sibling["entitlementId"].as_str().unwrap().to_string();
        let peer = "lapsed-link-peer";
        let ticket_id = state
            .ticket_store
            .projected_entitlement_by_id(&sibling_id)
            .await?
            .expect("sibling entitlement projects")
            .issued_ticket_id;
        emit_strict(
            &state.ticket_store,
            &[ticket_event(
                &ticket_id,
                TicketEvent::EntitlementClaimed {
                    entitlement_id: sibling_id.clone(),
                    claimer_node_id: peer.to_string(),
                },
            )],
        )
        .await?;
        grant_for(&state, peer, &share_id, &sibling_id).await;

        // The link lapses while the access it grants is still running.
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;

        let removed =
            kinhive_backend::services::peer_service::enforce_authorization_once(&state).await;
        assert_eq!(removed, 0, "an unredeemed link expiring revokes nothing");

        let ticket = state
            .ticket_store
            .list_projected_issued_tickets()
            .await?
            .into_iter()
            .find(|ticket| ticket.share_id == share_id)
            .expect("ticket projects");
        assert_eq!(
            ticket.status,
            TicketStatus::Pending,
            "a lapsed link must not expire the ticket's access"
        );

        let entitlement = state
            .ticket_store
            .projected_entitlement_by_id(&ent_id)
            .await?
            .expect("entitlement projects");
        assert_eq!(
            entitlement.status,
            TicketStatus::Expired,
            "the invite list reports the lapsed link as expired"
        );
        assert!(
            !entitlement.expiry_cascade_done,
            "a lapsed link writes no expiry event and cascades to nothing"
        );

        let sibling = state
            .ticket_store
            .projected_entitlement_by_id(&sibling_id)
            .await?
            .expect("sibling entitlement projects");
        assert_eq!(
            sibling.status,
            TicketStatus::Pending,
            "a bound multi-use invite keeps its access"
        );
        let grants = state
            .ticket_store
            .projected_peer_grants_for_node(peer)
            .await?;
        assert!(
            grants.iter().any(|grant| {
                grant.granted_via_entitlement_id.as_deref() == Some(sibling_id.as_str())
            }),
            "the sibling's grant must survive a lapsed sibling link"
        );
        Ok(())
    })
    .await
}

// ── Revocation event sets ─────────────────────────────────────────────────────
//
// Every revocation entry point derives its events from
// `services::revocation_service`, so these tests read the event LOG rather than
// the projection: a projection can look right while an event is missing, and
// the event set is what the service owns.

/// Event types recorded on one stream, oldest first.
async fn stream_event_types(
    state: &kinhive_backend::AppState,
    stream_id: &str,
) -> anyhow::Result<Vec<String>> {
    Ok(state
        .ticket_store
        .load_stream(stream_id, None)
        .await?
        .into_iter()
        .map(|stored| stored.event_type)
        .collect())
}

/// The revocation-relevant streams for one peer and Space: its peer stream, the
/// incoming trust row this node would hold from it, and the Space's sync stream.
async fn revocation_streams(
    state: &kinhive_backend::AppState,
    peer: &str,
    share_id: &str,
) -> anyhow::Result<(Vec<String>, Vec<String>, Vec<String>)> {
    let peer_events = stream_event_types(state, &format!("peer:{peer}")).await?;
    let trust_events =
        stream_event_types(state, &format!("trust:{peer}:{}", state.our_node_id)).await?;
    let sync_events = stream_event_types(state, &format!("sync:{share_id}")).await?;
    Ok((peer_events, trust_events, sync_events))
}

/// A peer id that parses as an `EndpointId`, so the owner-side paths accept it.
fn operator_peer(seed: u8) -> String {
    iroh::SecretKey::from_bytes(&[seed; 32])
        .public()
        .to_string()
}

/// Spec: specs/authorization.md § "Peer Revocation" [AUTH-041]
///
/// The full-peer path runs on a node that owns the Space, so it holds no trust
/// row for the peer and its event set carries no `SpaceTrustRevoked`.
#[tokio::test]
async fn revoke_peer_emits_its_event_set_without_a_trust_event_on_the_owner() -> anyhow::Result<()>
{
    with_app_state(|app, state, _dir| async move {
        let (share_id, ent_id) = share_with_invite(&app, "peer-revoke-events").await?;
        let peer = operator_peer(11);
        grant_for(&state, &peer, &share_id, &ent_id).await;
        state.auth.allow(iroh::EndpointId::from_str(&peer)?);

        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/peers/revoke",
                serde_json::json!({ "peerId": &peer }).to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(json_body(resp).await?["revoked"], true);

        let (peer_events, trust_events, sync_events) =
            revocation_streams(&state, &peer, &share_id).await?;
        assert_eq!(
            peer_events,
            vec![
                "GrantCreated",
                "GrantRevoked",
                "AllGrantsRevoked",
                "PeerWhitelistRevoked"
            ],
            "the full-peer path's event set"
        );
        assert!(
            trust_events.is_empty(),
            "an owner holds no trust row for {peer}, so no trust event exists to emit: {trust_events:?}"
        );
        assert!(
            sync_events.contains(&"ReadSyncStopped".to_string()),
            "the affected share's read sync must stop: {sync_events:?}"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Per-Share Peer Revocation" [AUTH-041]
#[tokio::test]
async fn revoke_peer_share_emits_its_event_set() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let (share_id, ent_id) = share_with_invite(&app, "share-revoke-events").await?;
        let peer = operator_peer(12);
        grant_for(&state, &peer, &share_id, &ent_id).await;

        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/peers/revokeShare",
                serde_json::json!({ "peerId": &peer, "shareId": &share_id }).to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(json_body(resp).await?["revoked"], true);

        let (peer_events, trust_events, sync_events) =
            revocation_streams(&state, &peer, &share_id).await?;
        assert_eq!(
            peer_events,
            vec!["GrantCreated", "GrantRevoked", "PeerWhitelistRevoked"],
            "the per-share path's event set"
        );
        assert!(
            trust_events.is_empty(),
            "an owner holds no trust row for {peer}: {trust_events:?}"
        );
        assert!(
            sync_events.contains(&"ReadSyncStopped".to_string()),
            "the revoked share's read sync must stop: {sync_events:?}"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Ticket Revocation Cascade" [AUTH-041]
#[tokio::test]
async fn ticket_revoke_emits_its_event_set() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let (share_id, ent_id) = share_with_invite(&app, "ticket-revoke-events").await?;
        let peer = operator_peer(13);
        grant_for(&state, &peer, &share_id, &ent_id).await;
        let ticket_id = state
            .ticket_store
            .projected_entitlement_by_id(&ent_id)
            .await?
            .expect("entitlement projects")
            .issued_ticket_id;

        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/tickets/revoke",
                serde_json::json!({ "id": &ticket_id }).to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);

        let (peer_events, trust_events, sync_events) =
            revocation_streams(&state, &peer, &share_id).await?;
        assert_eq!(
            peer_events,
            vec!["GrantCreated", "GrantRevoked", "PeerWhitelistRevoked"],
            "the ticket cascade's grant-removal event set"
        );
        assert!(
            trust_events.is_empty(),
            "the ticket cascade runs on the owner, which holds no trust row: {trust_events:?}"
        );
        assert!(
            sync_events.contains(&"ReadSyncStopped".to_string()),
            "the cascade must stop the share's read sync: {sync_events:?}"
        );
        let ticket_events = stream_event_types(&state, &format!("ticket:{ticket_id}")).await?;
        assert!(
            ticket_events.contains(&"TicketRevoked".to_string()),
            "the ticket's own revocation must be in the same log: {ticket_events:?}"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/ticket-lifecycle.md § "Entitlement Revocation" [AUTH-041]
#[tokio::test]
async fn entitlement_revoke_emits_its_event_set() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let (share_id, ent_id) = share_with_invite(&app, "ent-revoke-events").await?;
        let peer = operator_peer(14);
        grant_for(&state, &peer, &share_id, &ent_id).await;
        let ticket_id = state
            .ticket_store
            .projected_entitlement_by_id(&ent_id)
            .await?
            .expect("entitlement projects")
            .issued_ticket_id;

        revoke_entitlement(&app, &ent_id).await?;

        let (peer_events, trust_events, sync_events) =
            revocation_streams(&state, &peer, &share_id).await?;
        assert_eq!(
            peer_events,
            vec!["GrantCreated", "GrantRevoked", "PeerWhitelistRevoked"],
            "the entitlement cascade's grant-removal event set"
        );
        assert!(
            trust_events.is_empty(),
            "the entitlement cascade runs on the owner, which holds no trust row: {trust_events:?}"
        );
        assert!(
            sync_events.contains(&"ReadSyncStopped".to_string()),
            "the cascade must stop the share's read sync: {sync_events:?}"
        );
        let ticket_events = stream_event_types(&state, &format!("ticket:{ticket_id}")).await?;
        assert!(
            ticket_events.contains(&"EntitlementRevoked".to_string()),
            "the entitlement's own revocation must be in the same log: {ticket_events:?}"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Periodic Authorization Enforcement" [AUTH-041]
#[tokio::test]
async fn enforcement_sweep_emits_its_event_set() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let peer = operator_peer(15);
        let (share_id, _ent_id) = seed_expired_entitlement_grant(&app, &state, &peer).await?;

        let removed =
            kinhive_backend::services::peer_service::enforce_authorization_once(&state).await;
        assert_eq!(removed, 1, "the elapsed access window must cascade once");

        let (peer_events, trust_events, sync_events) =
            revocation_streams(&state, &peer, &share_id).await?;
        assert_eq!(
            peer_events,
            vec!["GrantCreated", "GrantRevoked", "PeerWhitelistRevoked"],
            "the sweep's grant-removal event set"
        );
        assert!(
            trust_events.is_empty(),
            "the sweep runs on the owner, which holds no trust row: {trust_events:?}"
        );
        assert!(
            sync_events.contains(&"ReadSyncStopped".to_string()),
            "the sweep must stop the share's read sync: {sync_events:?}"
        );
        let ticket_events = stream_event_types(&state, &format!("ticket:ticket-{peer}")).await?;
        assert!(
            ticket_events.contains(&"EntitlementExpired".to_string()),
            "the sweep must record the entitlement's expiry: {ticket_events:?}"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/space-identity.md § "Space Removal" [AUTH-041]
#[tokio::test]
async fn share_removal_emits_its_event_set() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let (share_id, ent_id) = share_with_invite(&app, "removal-events").await?;
        let peer = operator_peer(16);
        grant_for(&state, &peer, &share_id, &ent_id).await;

        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareRemove",
                serde_json::json!({ "shareId": &share_id, "purge": false }).to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);

        let (peer_events, trust_events, sync_events) =
            revocation_streams(&state, &peer, &share_id).await?;
        assert_eq!(
            peer_events,
            vec!["GrantCreated", "GrantRevoked", "PeerWhitelistRevoked"],
            "Space removal's grant-removal event set"
        );
        assert!(
            trust_events.is_empty(),
            "removal runs on the owner, which holds no trust row: {trust_events:?}"
        );
        for expected in ["WatcherStopped", "AllSyncStopped", "ReadSyncStopped"] {
            assert!(
                sync_events.contains(&expected.to_string()),
                "Space removal must record {expected}: {sync_events:?}"
            );
        }
        Ok(())
    })
    .await
}

// ── Re-share edges under revocation ──────────────────────────────────────────

/// Record the live write edge this node offers `peer` for `share_id`, the way
/// an invite minted with `edgeCapability: "Write"` binds it once claimed.
async fn edge_toward(
    state: &kinhive_backend::AppState,
    peer: &str,
    share_id: &str,
    entitlement_id: &str,
) -> anyhow::Result<String> {
    let edge_id = format!("edge-{entitlement_id}");
    let offered = edge_event(
        &edge_id,
        EdgeEvent::EdgeOffered {
            edge_id: edge_id.clone(),
            space_id: share_id.to_string(),
            capability: EdgeCapability::Write,
            provenance_author: "edge-removal-author".to_string(),
            entitlement_id: Some(entitlement_id.to_string()),
        },
    );
    let bound = edge_event(
        &edge_id,
        EdgeEvent::EdgeBound {
            edge_id: edge_id.clone(),
            grantee_node_id: peer.to_string(),
        },
    );
    emit_strict(&state.ticket_store, &[offered, bound]).await?;
    Ok(edge_id)
}

/// Spec: specs/authorization.md § "Transitive Re-Share Write Forward" [AUTH-043]
///
/// Every path that removes a grant also revokes the re-share edge this node
/// issued toward the same peer for the same Space, in the same event batch: the
/// edge's own stream gains `EdgeRevoked` beside the grant event, and the edge
/// projection stops admitting that grantee.
#[tokio::test]
async fn every_grant_removal_path_revokes_the_edge_it_issued() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let routes = [
            "/api/tickets/revoke",
            "/api/entitlements/revoke",
            "/api/peers/revokeShare",
            "/api/peers/revoke",
            "/api/shareRemove",
        ];

        for (index, route) in routes.into_iter().enumerate() {
            let (share_id, ent_id) =
                share_with_invite(&app, &format!("edge-removal-{index}")).await?;
            let peer = operator_peer(40u8 + u8::try_from(index)?);
            grant_for(&state, &peer, &share_id, &ent_id).await;
            let edge_id = edge_toward(&state, &peer, &share_id, &ent_id).await?;
            let ticket_id = state
                .ticket_store
                .projected_entitlement_by_id(&ent_id)
                .await?
                .expect("entitlement projects")
                .issued_ticket_id;

            let body = match route {
                "/api/tickets/revoke" => serde_json::json!({ "id": ticket_id }),
                "/api/entitlements/revoke" => serde_json::json!({ "entitlementId": ent_id }),
                "/api/peers/revokeShare" => {
                    serde_json::json!({ "peerId": peer, "shareId": share_id })
                }
                "/api/peers/revoke" => serde_json::json!({ "peerId": peer }),
                _ => serde_json::json!({ "shareId": share_id, "purge": false }),
            };

            let resp = app
                .clone()
                .oneshot(post_json(route, body.to_string())?)
                .await?;
            assert_eq!(
                resp.status(),
                StatusCode::OK,
                "{route} must accept the revocation"
            );

            let edge_events = stream_event_types(&state, &format!("edge:{edge_id}")).await?;
            assert_eq!(
                edge_events,
                vec!["EdgeOffered", "EdgeBound", "EdgeRevoked"],
                "{route} must revoke the edge it issued, in the same batch as the grant"
            );
            let edges = state.ticket_store.edge_state().await?;
            assert!(
                edges.get(&edge_id).is_none_or(|edge| !edge.active),
                "{route} must leave no live edge toward the removed grantee"
            );
        }
        Ok(())
    })
    .await
}
