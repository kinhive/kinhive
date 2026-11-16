mod common;

use axum::body::Body;
use http::{Request, StatusCode};
use tower::ServiceExt;

use common::support::{json_body, post_json, with_app_state};

fn delete_json(uri: &str, body: impl Into<String>) -> anyhow::Result<Request<Body>> {
    Ok(Request::builder()
        .method("DELETE")
        .uri(uri)
        .header("Content-Type", "application/json")
        .body(Body::from(body.into()))?)
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-001] [TRUST-003]
#[tokio::test]
async fn trust_grant_creates_and_lists() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        // Grant trust to a peer for a space.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "space-1",
                    "canDiscover": true,
                    "canSyncFrom": true,
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = json_body(resp).await?;
        assert_eq!(body["ok"], true);

        // List grants — should contain the new grant.
        let list_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/trust/grants")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(list_resp.status(), StatusCode::OK);
        let grants = json_body(list_resp).await?;
        let grants_arr = grants.as_array().unwrap();
        assert_eq!(grants_arr.len(), 1);
        assert_eq!(grants_arr[0]["granteeNodeId"], "peer-abc");
        assert_eq!(grants_arr[0]["spaceId"], "space-1");
        assert_eq!(grants_arr[0]["canDiscover"], true);
        assert_eq!(grants_arr[0]["canSyncFrom"], true);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-001]
///
/// A payload written against the retired announce capability still applies:
/// unknown fields are ignored, so an older client keeps working.
#[tokio::test]
async fn trust_grant_ignores_the_retired_announce_field() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-legacy",
                    "spaceId": "space-legacy",
                    "canDiscover": true,
                    "canSyncFrom": true,
                    "canAnnounceTo": true
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);

        let list_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/trust/grants")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(list_resp.status(), StatusCode::OK);
        let grants = json_body(list_resp).await?;
        let row = &grants.as_array().unwrap()[0];
        assert_eq!(row["granteeNodeId"], "peer-legacy");
        assert_eq!(row["canDiscover"], true);
        assert_eq!(row["canSyncFrom"], true);
        assert!(row.get("canAnnounceTo").is_none());

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-001]
#[tokio::test]
async fn trust_grant_update_changes_caps() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        // Initial grant.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "space-1",
                    "canDiscover": true,
                    "canSyncFrom": false
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);

        // Update grant — change canSyncFrom.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "space-1",
                    "canDiscover": true,
                    "canSyncFrom": true,
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);

        // Verify updated caps.
        let list_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/trust/grants")
                    .body(Body::empty())?,
            )
            .await?;
        let grants = json_body(list_resp).await?;
        let grants_arr = grants.as_array().unwrap();
        assert_eq!(grants_arr.len(), 1);
        assert_eq!(grants_arr[0]["canSyncFrom"], true);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-002]
#[tokio::test]
async fn trust_revoke_removes_grant() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        // Create a grant.
        app.clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "space-1",
                    "canDiscover": true,
                    "canSyncFrom": false
                })
                .to_string(),
            )?)
            .await?;

        // Revoke it.
        let resp = app
            .clone()
            .oneshot(delete_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "space-1"
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = json_body(resp).await?;
        assert_eq!(body["revoked"], true);

        // List grants — should be empty.
        let list_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/trust/grants")
                    .body(Body::empty())?,
            )
            .await?;
        let grants = json_body(list_resp).await?;
        let grants_arr = grants.as_array().unwrap();
        assert!(grants_arr.is_empty());

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-002]
#[tokio::test]
async fn trust_revoke_nonexistent_returns_false() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        let resp = app
            .clone()
            .oneshot(delete_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-does-not-exist",
                    "spaceId": "space-1"
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = json_body(resp).await?;
        assert_eq!(body["revoked"], false);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-001]
#[tokio::test]
async fn trust_grant_validation_rejects_empty_fields() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        // Empty granteeNodeId.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "",
                    "spaceId": "space-1",
                    "canDiscover": true
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        // Empty spaceId.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "",
                    "canDiscover": true
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-001] [TRUST-005]
#[tokio::test]
async fn trust_grant_rejects_wildcard_space() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "*",
                    "canDiscover": true,
                    "canSyncFrom": true,
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let body = json_body(resp).await?;
        assert!(
            body["error"]
                .as_str()
                .unwrap_or_default()
                .contains("one Space"),
            "the 400 body names the rule: {body}"
        );

        // The refused grant leaves no row behind.
        let list_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/trust/grants")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(list_resp.status(), StatusCode::OK);
        assert!(json_body(list_resp).await?.as_array().unwrap().is_empty());

        // The same request naming one Space is accepted.
        let ok = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "space-1",
                    "canDiscover": true,
                    "canSyncFrom": true,
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(ok.status(), StatusCode::OK);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-004] [TRUST-005]
///
/// A grant event naming `"*"` — what an older node wrote — resolves nothing, so it never
/// reaches the discoverable listing while the grant beside it does.
#[tokio::test]
async fn discoverable_never_lists_a_wildcard_grant() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let granter = "peer-granter";
        let grantee = state.our_node_id.clone();
        for space in ["*", "space-in"] {
            let event = kinhive_backend::event_emitter::trust_event(
                format!("{granter}:{grantee}"),
                kinhive_backend::domain::trust_reducer::TrustEvent::SpaceTrustGranted {
                    granter_node_id: granter.to_string(),
                    grantee_node_id: grantee.clone(),
                    space_id: space.to_string(),
                    capabilities: kinhive_backend::domain::trust_reducer::TrustCaps {
                        can_discover: true,
                        can_sync_from: true,
                    },
                },
            );
            kinhive_backend::event_emitter::emit_strict(&state.ticket_store, &[event])
                .await
                .expect("emit trust event");
        }

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/trust/discoverable")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let entries = json_body(resp).await?;
        let arr = entries.as_array().unwrap();
        assert_eq!(arr.len(), 1, "only the per-Space grant is discoverable");
        assert_eq!(arr[0]["spaceId"], "space-in");

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-001] [TRUST-003]
#[tokio::test]
async fn trust_multiple_spaces_per_peer() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        // Grant trust for two different spaces to the same peer.
        app.clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "space-1",
                    "canDiscover": true
                })
                .to_string(),
            )?)
            .await?;

        app.clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "space-2",
                    "canDiscover": true,
                    "canSyncFrom": true
                })
                .to_string(),
            )?)
            .await?;

        let list_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/trust/grants")
                    .body(Body::empty())?,
            )
            .await?;
        let grants = json_body(list_resp).await?;
        let grants_arr = grants.as_array().unwrap();
        assert_eq!(grants_arr.len(), 2);

        // Revoke only space-1.
        app.clone()
            .oneshot(delete_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-abc",
                    "spaceId": "space-1"
                })
                .to_string(),
            )?)
            .await?;

        let list_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/trust/grants")
                    .body(Body::empty())?,
            )
            .await?;
        let grants = json_body(list_resp).await?;
        let grants_arr = grants.as_array().unwrap();
        assert_eq!(grants_arr.len(), 1);
        assert_eq!(grants_arr[0]["spaceId"], "space-2");

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-004]
#[tokio::test]
async fn discoverable_lists_inbound_can_discover_grants() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let granter = "peer-granter";
        let grantee = state.our_node_id.clone();
        for (space, can_discover) in [("space-in", true), ("space-out", false)] {
            let event = kinhive_backend::event_emitter::trust_event(
                format!("{granter}:{grantee}"),
                kinhive_backend::domain::trust_reducer::TrustEvent::SpaceTrustGranted {
                    granter_node_id: granter.to_string(),
                    grantee_node_id: grantee.clone(),
                    space_id: space.to_string(),
                    capabilities: kinhive_backend::domain::trust_reducer::TrustCaps {
                        can_discover,
                        can_sync_from: true,
                    },
                },
            );
            kinhive_backend::event_emitter::emit_strict(&state.ticket_store, &[event])
                .await
                .expect("emit trust event");
        }

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/trust/discoverable")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let entries = json_body(resp).await?;
        let arr = entries.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["granterNodeId"], granter);
        assert_eq!(arr[0]["spaceId"], "space-in");
        assert_eq!(arr[0]["canSyncFrom"], true);

        Ok(())
    })
    .await
}

// ── Bundles and the creation-time default ───────────────────────────────────

/// Create a Space and return its id.
async fn create_space(app: &axum::Router, name: &str) -> anyhow::Result<String> {
    let resp = app
        .clone()
        .oneshot(post_json(
            "/api/shareCreate",
            serde_json::json!({ "name": name }).to_string(),
        )?)
        .await?;
    assert_eq!(resp.status(), StatusCode::OK, "shareCreate for {name}");
    let body = json_body(resp).await?;
    Ok(body["id"].as_str().expect("share id").to_string())
}

async fn list_grants(app: &axum::Router) -> anyhow::Result<Vec<serde_json::Value>> {
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/trust/grants")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = json_body(resp).await?;
    Ok(body.as_array().cloned().unwrap_or_default())
}

async fn list_peer_trust(app: &axum::Router) -> anyhow::Result<Vec<serde_json::Value>> {
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/trust/peers")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = json_body(resp).await?;
    Ok(body.as_array().cloned().unwrap_or_default())
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-001] [TRUST-007]
#[tokio::test]
async fn bundle_grant_creates_one_edge_per_space_and_reports_the_count() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        let mut spaces = Vec::new();
        for name in ["alpha", "beta", "gamma"] {
            spaces.push(create_space(&app, name).await?);
        }

        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-bundle",
                    "spaceIds": spaces,
                    "canDiscover": true,
                    "canSyncFrom": true,
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = json_body(resp).await?;
        assert_eq!(body["grantsCreated"], 3, "one edge per Space: {body}");
        assert_eq!(body["grantsUpdated"], 0);
        assert_eq!(body["spaceIds"], serde_json::json!(spaces));
        let bundle_id = body["bundleId"]
            .as_str()
            .expect("a bundle request issues a bundle id")
            .to_string();

        let grants = list_grants(&app).await?;
        assert_eq!(grants.len(), 3, "one grant event per Space");
        for row in &grants {
            assert_eq!(row["granteeNodeId"], "peer-bundle");
            assert_eq!(
                row["bundleId"], bundle_id,
                "each edge names the bundle that issued it"
            );
            assert_eq!(row["canDiscover"], true);
            assert_eq!(row["canSyncFrom"], true);
        }

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-005] [TRUST-007]
#[tokio::test]
async fn bundle_grant_refuses_the_whole_request_and_writes_nothing() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        let space = create_space(&app, "alpha").await?;

        for (label, space_ids) in [
            (
                "an unknown Space",
                serde_json::json!([space, "not-a-space"]),
            ),
            ("the wildcard key", serde_json::json!([space, "*"])),
            ("one Space twice", serde_json::json!([space, space])),
            ("an empty list", serde_json::json!([])),
        ] {
            let resp = app
                .clone()
                .oneshot(post_json(
                    "/api/trust/grant",
                    serde_json::json!({
                        "granteeNodeId": "peer-bundle",
                        "spaceIds": space_ids,
                        "canDiscover": true,
                        "canSyncFrom": true,
                    })
                    .to_string(),
                )?)
                .await?;
            assert_eq!(
                resp.status(),
                StatusCode::BAD_REQUEST,
                "{label} must refuse the whole request"
            );
            assert!(
                list_grants(&app).await?.is_empty(),
                "{label} must leave no grant behind"
            );
        }

        // Both forms at once, and neither form, are refused too.
        for (label, payload) in [
            (
                "both forms",
                serde_json::json!({
                    "granteeNodeId": "peer-bundle",
                    "spaceId": space,
                    "spaceIds": [space],
                }),
            ),
            (
                "neither form",
                serde_json::json!({
                    "granteeNodeId": "peer-bundle",
                    "canDiscover": true,
                }),
            ),
        ] {
            let resp = app
                .clone()
                .oneshot(post_json("/api/trust/grant", payload.to_string())?)
                .await?;
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "{label}");
        }

        // The same list without a bad entry is accepted, so the refusals above are the rule.
        let ok = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-bundle",
                    "spaceIds": [space],
                    "canDiscover": true,
                    "canSyncFrom": true,
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(ok.status(), StatusCode::OK);
        assert_eq!(json_body(ok).await?["grantsCreated"], 1);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-008]
#[tokio::test]
async fn space_creation_grants_peers_whose_default_is_on() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        for (peer, include) in [("peer-on", true), ("peer-off", false)] {
            let resp = app
                .clone()
                .oneshot(post_json(
                    "/api/trust/new-space-default",
                    serde_json::json!({
                        "granteeNodeId": peer,
                        "includeInNewSpaces": include,
                    })
                    .to_string(),
                )?)
                .await?;
            assert_eq!(resp.status(), StatusCode::OK);
        }

        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                serde_json::json!({ "name": "delta" }).to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let created = json_body(resp).await?;
        let space_id = created["id"].as_str().expect("share id").to_string();
        assert_eq!(
            created["autoGrantedPeers"],
            serde_json::json!(["peer-on"]),
            "the create response lists the peers it granted"
        );

        let grants = list_grants(&app).await?;
        assert_eq!(grants.len(), 1, "only the toggled peer gains an edge");
        assert_eq!(grants[0]["granteeNodeId"], "peer-on");
        assert_eq!(grants[0]["spaceId"], space_id);
        assert_eq!(grants[0]["canDiscover"], true);
        assert_eq!(grants[0]["canSyncFrom"], true);
        assert_eq!(
            grants[0]["bundleId"],
            format!("new-space:{space_id}"),
            "a creation-time grant names the create action as its bundle"
        );

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-002] [TRUST-007]
#[tokio::test]
async fn revoking_one_edge_leaves_the_bundle_siblings_intact() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        let first = create_space(&app, "alpha").await?;
        let second = create_space(&app, "beta").await?;
        let third = create_space(&app, "gamma").await?;

        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-bundle",
                    "spaceIds": [first, second, third],
                    "canDiscover": true,
                    "canSyncFrom": true,
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);

        let resp = app
            .clone()
            .oneshot(delete_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-bundle",
                    "spaceId": first,
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = json_body(resp).await?;
        assert_eq!(body["revoked"], true);
        assert_eq!(body["revokedCount"], 1);

        let grants = list_grants(&app).await?;
        assert_eq!(grants.len(), 2, "the siblings survive a single-edge revoke");
        let mut remaining: Vec<&str> = grants
            .iter()
            .map(|row| row["spaceId"].as_str().unwrap())
            .collect();
        remaining.sort();
        let mut expected = vec![second.as_str(), third.as_str()];
        expected.sort();
        assert_eq!(remaining, expected);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-002] [TRUST-007]
#[tokio::test]
async fn revoking_a_bundle_removes_exactly_the_edges_it_created() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        let first = create_space(&app, "alpha").await?;
        let second = create_space(&app, "beta").await?;
        let unrelated = create_space(&app, "gamma").await?;

        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-bundle",
                    "spaceIds": [first, second],
                    "canDiscover": true,
                    "canSyncFrom": true,
                })
                .to_string(),
            )?)
            .await?;
        let bundle_id = json_body(resp).await?["bundleId"]
            .as_str()
            .expect("bundle id")
            .to_string();

        // An edge granted on its own, beside the bundle.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-bundle",
                    "spaceId": unrelated,
                    "canDiscover": true,
                    "canSyncFrom": false,
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);

        let resp = app
            .clone()
            .oneshot(delete_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-bundle",
                    "bundleId": bundle_id,
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = json_body(resp).await?;
        assert_eq!(body["revoked"], true);
        assert_eq!(body["revokedCount"], 2);

        let grants = list_grants(&app).await?;
        assert_eq!(grants.len(), 1, "a grant outside the bundle is untouched");
        assert_eq!(grants[0]["spaceId"], unrelated);
        assert!(grants[0]["bundleId"].is_null());

        // The bundle is gone, so a second revoke removes nothing.
        let resp = app
            .clone()
            .oneshot(delete_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-bundle",
                    "bundleId": bundle_id,
                })
                .to_string(),
            )?)
            .await?;
        let body = json_body(resp).await?;
        assert_eq!(body["revoked"], false);
        assert_eq!(body["revokedCount"], 0);

        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Trust API Contract" [TRUST-009]
#[tokio::test]
async fn peer_trust_view_lists_spaces_bundle_and_the_creation_time_default() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        let first = create_space(&app, "alpha").await?;
        let second = create_space(&app, "beta").await?;

        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/grant",
                serde_json::json!({
                    "granteeNodeId": "peer-view",
                    "spaceIds": [first, second],
                    "canDiscover": true,
                    "canSyncFrom": true,
                })
                .to_string(),
            )?)
            .await?;
        let bundle_id = json_body(resp).await?["bundleId"]
            .as_str()
            .expect("bundle id")
            .to_string();

        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/new-space-default",
                serde_json::json!({
                    "granteeNodeId": "peer-view",
                    "includeInNewSpaces": true,
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);

        let peers = list_peer_trust(&app).await?;
        assert_eq!(peers.len(), 1);
        assert_eq!(peers[0]["granteeNodeId"], "peer-view");
        assert_eq!(peers[0]["includeInNewSpaces"], true);
        let edges = peers[0]["grants"].as_array().expect("grants array");
        assert_eq!(edges.len(), 2);
        for edge in edges {
            assert_eq!(edge["bundleId"], bundle_id);
        }

        // Clearing the default is reflected in the same view.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/trust/new-space-default",
                serde_json::json!({
                    "granteeNodeId": "peer-view",
                    "includeInNewSpaces": false,
                })
                .to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let peers = list_peer_trust(&app).await?;
        assert_eq!(peers[0]["includeInNewSpaces"], false);

        Ok(())
    })
    .await
}
