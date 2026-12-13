//! Diagnostics bundle and client-event ingest tests.

mod common;

use std::io::{Cursor, Read};

use axum::body::Body;
use common::support::{json_body, with_app, with_app_state};
use http::{Request, StatusCode};
use kinhive_backend::services::blob_reclaim::SWEEP_INTERVAL;
use tower::ServiceExt;

/// Member names the archive must carry, in the order the bundle writes them.
const MEMBERS: [&str; 9] = [
    "node-info.json",
    "config.json",
    "activity.json",
    "download-stats.json",
    "provider-stats.json",
    "client-events.json",
    "blob-reclaim.json",
    "space_shadow.json",
    "collectedAt.json",
];

async fn bundle_bytes(app: axum::Router) -> anyhow::Result<(Vec<u8>, http::HeaderMap)> {
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/api/diagnostics/bundle")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let headers = resp.headers().clone();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX).await?;
    Ok((bytes.to_vec(), headers))
}

fn read_member(
    archive: &mut zip::ZipArchive<Cursor<&Vec<u8>>>,
    name: &str,
) -> anyhow::Result<String> {
    let mut file = archive.by_name(name)?;
    let mut body = String::new();
    file.read_to_string(&mut body)?;
    Ok(body)
}

/// Spec: specs/api-surface.md § "Diagnostics Bundle" [DIAG-001]
#[tokio::test]
async fn bundle_contains_every_member() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        // The node-info member is compared against a direct call, so the archive
        // is proven to serialise the endpoint's own payload rather than a shape
        // of its own.
        let direct = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/nodeInfo")
                    .body(Body::empty())?,
            )
            .await?;
        let direct = json_body(direct).await?;

        let (bytes, headers) = bundle_bytes(app).await?;
        assert_eq!(
            headers.get(http::header::CONTENT_TYPE).unwrap(),
            "application/zip"
        );

        let mut archive = zip::ZipArchive::new(Cursor::new(&bytes))?;
        let names: Vec<String> = (0..archive.len())
            .map(|i| archive.by_index(i).unwrap().name().unwrap().to_string())
            .collect();
        assert_eq!(names, MEMBERS);

        let node_info: serde_json::Value =
            serde_json::from_str(&read_member(&mut archive, "node-info.json")?)?;
        assert_eq!(node_info, direct);
        Ok(())
    })
    .await
}

/// Spec: specs/authorization.md § "Space Control Plane" [AUTH-047]
#[tokio::test]
async fn space_shadow_member_is_bounded() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let (bytes, _headers) = bundle_bytes(app).await?;
        let mut archive = zip::ZipArchive::new(Cursor::new(&bytes))?;
        let body = read_member(&mut archive, "space_shadow.json")?;
        let member: serde_json::Value = serde_json::from_str(&body)?;
        assert_eq!(member["input"], "revocation-projection");
        for key in [
            "security_disagreements",
            "expected_divergences",
            "agreement",
            "faults",
            "reason_no_projection",
            "reason_no_head",
            "dropped",
        ] {
            assert!(member[key].is_u64(), "the member must carry {key}");
        }
        let samples = member["samples"].as_array().expect("samples array");
        assert!(
            samples.len() <= 32,
            "the ring is bounded at 32 samples, got {}",
            samples.len()
        );
        assert!(
            body.len() < 16 * 1024,
            "a full member stays far below the bundle cap, got {} bytes",
            body.len()
        );
        Ok(())
    })
    .await
}

/// Spec: specs/api-surface.md § "Diagnostics Bundle" [DIAG-001]
#[tokio::test]
async fn bundle_carries_no_log_and_a_collection_time() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let (bytes, headers) = bundle_bytes(app).await?;
        let header_time = headers
            .get("x-kinhive-collected-at")
            .expect("collection time header")
            .to_str()?
            .to_string();
        assert!(
            chrono::DateTime::parse_from_rfc3339(&header_time).is_ok(),
            "the header must carry an RFC 3339 timestamp, got {header_time}"
        );

        let mut archive = zip::ZipArchive::new(Cursor::new(&bytes))?;

        // No log member, under any name.
        let names: Vec<String> = (0..archive.len())
            .map(|i| archive.by_index(i).unwrap().name().unwrap().to_string())
            .collect();
        assert!(
            !names.iter().any(|name| name.contains("log")),
            "the archive must carry no log member, got {names:?}"
        );

        let collected: serde_json::Value =
            serde_json::from_str(&read_member(&mut archive, "collectedAt.json")?)?;
        let collected_at = collected["collectedAt"].as_str().expect("collectedAt");
        assert!(
            chrono::DateTime::parse_from_rfc3339(collected_at).is_ok(),
            "collectedAt must be RFC 3339, got {collected_at}"
        );
        assert!(
            collected_at.ends_with('Z'),
            "collectedAt must be UTC, got {collected_at}"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/api-surface.md § "Diagnostics Bundle" [DIAG-001]
#[tokio::test]
async fn bundle_config_carries_no_secrets() -> anyhow::Result<()> {
    with_app(|app, dir| async move {
        // The admin token the app was started with is the value a leak would
        // carry: it is seeded into the data dir before the bundle is asked for.
        let token = std::fs::read_to_string(dir.path().join("admin.token"))?;
        let token = token.trim().to_string();
        assert!(!token.is_empty());

        let (bytes, _) = bundle_bytes(app).await?;
        let mut archive = zip::ZipArchive::new(Cursor::new(&bytes))?;

        let config = read_member(&mut archive, "config.json")?;
        assert!(
            !config.contains(&token),
            "config.json must not carry the admin token"
        );
        assert!(
            !config.to_lowercase().contains("token"),
            "config.json must carry no token-shaped key, got {config}"
        );
        // The effective tuning values are still there, so the member is not
        // simply empty.
        let parsed: serde_json::Value = serde_json::from_str(&config)?;
        assert_eq!(parsed["DIAGNOSTICS_MAX_CLIENT_EVENTS"], 100);

        for name in MEMBERS {
            let body = read_member(&mut archive, name)?;
            assert!(
                !body.contains(&token),
                "{name} must not carry the admin token"
            );
        }
        Ok(())
    })
    .await
}

/// Spec: specs/api-surface.md § "Diagnostics Bundle" [DIAG-001]
#[tokio::test]
async fn api_diagnostics_bundle_carries_the_oldest_staged_plan_age() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        // Nothing staged: the member says so instead of being absent.
        let (bytes, _) = bundle_bytes(app.clone()).await?;
        let mut archive = zip::ZipArchive::new(Cursor::new(&bytes))?;
        let member: serde_json::Value =
            serde_json::from_str(&read_member(&mut archive, "blob-reclaim.json")?)?;
        assert!(
            member["oldestStagedPlanAgeSeconds"].is_null(),
            "nothing staged means no age, got {member}"
        );
        assert_eq!(member["sweepIntervalSeconds"], SWEEP_INTERVAL.as_secs());
        assert_eq!(
            member["stallThresholdSeconds"],
            SWEEP_INTERVAL.as_secs() * u64::from(state.config.blob_reclaim_stall_intervals)
        );

        // A staged plan reports its age through the same member.
        state
            .mirror_state
            .stage_blob_reclaim("share-doomed", &["hash-a".to_string()])
            .await?;
        let (bytes, _) = bundle_bytes(app).await?;
        let mut archive = zip::ZipArchive::new(Cursor::new(&bytes))?;
        let member: serde_json::Value =
            serde_json::from_str(&read_member(&mut archive, "blob-reclaim.json")?)?;
        assert!(
            member["oldestStagedPlanAgeSeconds"].is_u64(),
            "the staged plan's age reaches the bundle, got {member}"
        );
        Ok(())
    })
    .await
}

/// Spec: specs/api-surface.md § "Diagnostics Bundle" [DIAG-002]
#[tokio::test]
async fn client_event_ring_is_capped() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        for index in 0..(state.config.diagnostics_max_client_events + 5) {
            let body = serde_json::json!({
                "message": format!("boom {index}"),
                "stack": "at main.mts:1:1",
                "route": "/folders",
            });
            let resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/diagnostics/client-event")
                        .header("content-type", "application/json")
                        .body(Body::from(serde_json::to_vec(&body)?))?,
                )
                .await?;
            assert_eq!(resp.status(), StatusCode::NO_CONTENT);
        }

        assert_eq!(
            state.diagnostics_client_events.len().await,
            state.config.diagnostics_max_client_events,
            "the ring must stop at its cap"
        );

        // The newest report survives, the oldest is the one dropped.
        let events = state.diagnostics_client_events.list().await;
        let newest = serde_json::to_value(&events[0])?;
        let cap = state.config.diagnostics_max_client_events;
        assert_eq!(newest["message"], format!("boom {}", cap + 4));

        // The user-facing activity feed never sees a client error.
        assert!(
            state.activity_events().await.is_empty(),
            "client errors must not reach the activity feed"
        );

        // A later bundle carries the reports.
        let (bytes, _) = bundle_bytes(app).await?;
        let mut archive = zip::ZipArchive::new(Cursor::new(&bytes))?;
        let client_events: serde_json::Value =
            serde_json::from_str(&read_member(&mut archive, "client-events.json")?)?;
        assert_eq!(
            client_events.as_array().unwrap().len(),
            state.config.diagnostics_max_client_events
        );
        Ok(())
    })
    .await
}

/// Spec: specs/api-surface.md § "Diagnostics Bundle" [DIAG-002]
#[tokio::test]
async fn client_event_body_over_the_cap_is_rejected() -> anyhow::Result<()> {
    with_app(|app, _dir| async move {
        let oversized = "x".repeat(16 * 1024 + 1);
        let body = serde_json::json!({
            "message": oversized,
            "route": "/folders",
        });
        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/diagnostics/client-event")
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&body)?))?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
        Ok(())
    })
    .await
}
