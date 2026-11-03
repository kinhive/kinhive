//! Control-plane authentication behaviour: the HTTP API rejects any request
//! that does not present the node's admin bearer token.

mod common;

use common::support::{TestNode, json_body, post_json};
use http::{Request, StatusCode};
use http_body_util::BodyExt;
use kinhive_backend::admin_token;
use tower::ServiceExt;

fn bearer(token: &str) -> (http::HeaderName, http::HeaderValue) {
    (
        http::header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    )
}

fn get_request(uri: &str) -> anyhow::Result<Request<axum::body::Body>> {
    Ok(Request::builder()
        .uri(uri)
        .body(axum::body::Body::empty())?)
}

/// Spec: specs/operator-auth.md § "Token Verification" [OPAUTH-004]
#[tokio::test(flavor = "multi_thread")]
async fn request_without_token_is_rejected() -> anyhow::Result<()> {
    let node = TestNode::start().await?;

    let response = node
        .app_unauthed
        .clone()
        .oneshot(get_request("/api/nodeInfo")?)
        .await?;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response
            .headers()
            .get(http::header::WWW_AUTHENTICATE)
            .and_then(|v| v.to_str().ok()),
        Some("Bearer realm=\"kinhive\"")
    );
    let body = json_body(response).await?;
    assert!(body["error"].is_string());

    node.close().await;
    Ok(())
}

/// Spec: specs/operator-auth.md § "Token Verification" [OPAUTH-005]
#[tokio::test(flavor = "multi_thread")]
async fn wrong_token_is_rejected() -> anyhow::Result<()> {
    let node = TestNode::start().await?;
    let (name, value) = bearer("not-the-token");

    let response = node
        .app_unauthed
        .clone()
        .oneshot({
            let mut request = get_request("/api/nodeInfo")?;
            request.headers_mut().insert(name, value);
            request
        })
        .await?;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    node.close().await;
    Ok(())
}

/// Spec: specs/operator-auth.md § "Token Verification" [OPAUTH-004]
#[tokio::test(flavor = "multi_thread")]
async fn non_bearer_authorization_schemes_are_rejected() -> anyhow::Result<()> {
    let node = TestNode::start().await?;

    for value in ["Basic dXNlcjpwYXNz", "Bearer", "Bearer  ", "token abc"] {
        let response = node
            .app_unauthed
            .clone()
            .oneshot({
                let mut request = get_request("/api/nodeInfo")?;
                request
                    .headers_mut()
                    .insert(http::header::AUTHORIZATION, value.parse()?);
                request
            })
            .await?;
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "header value {value:?} must not authenticate"
        );
    }

    node.close().await;
    Ok(())
}

/// Spec: specs/operator-auth.md § "Token Verification" [OPAUTH-004]
#[tokio::test(flavor = "multi_thread")]
async fn valid_token_is_accepted() -> anyhow::Result<()> {
    let node = TestNode::start().await?;
    let token = admin_token::load_or_create_admin_token(node.path())?;
    let (name, value) = bearer(&token);

    let response = node
        .app_unauthed
        .clone()
        .oneshot({
            let mut request = get_request("/api/nodeInfo")?;
            request.headers_mut().insert(name, value);
            request
        })
        .await?;

    assert_eq!(response.status(), StatusCode::OK);

    node.close().await;
    Ok(())
}

/// Spec: specs/operator-auth.md § "Trust Boundary" [OPAUTH-001]
#[tokio::test(flavor = "multi_thread")]
async fn mutating_routes_require_the_token() -> anyhow::Result<()> {
    let node = TestNode::start().await?;
    let token = admin_token::load_or_create_admin_token(node.path())?;

    let denied = node
        .app_unauthed
        .clone()
        .oneshot(post_json("/api/admin/compact", "{}")?)
        .await?;
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);

    let (name, value) = bearer(&token);
    let allowed = node
        .app_unauthed
        .clone()
        .oneshot({
            let mut request = post_json("/api/admin/compact", "{}")?;
            request.headers_mut().insert(name, value);
            request
        })
        .await?;
    assert_eq!(allowed.status(), StatusCode::OK);

    node.close().await;
    Ok(())
}

/// Spec: specs/operator-auth.md § "Trust Boundary" [OPAUTH-001]
#[tokio::test(flavor = "multi_thread")]
async fn every_route_is_gated_not_only_mutating_ones() -> anyhow::Result<()> {
    let node = TestNode::start().await?;

    for uri in [
        "/api/nodeInfo",
        "/api/mounts",
        "/api/sharesList",
        "/api/activity",
        "/api/openapi.json",
    ] {
        let response = node.app_unauthed.clone().oneshot(get_request(uri)?).await?;
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "{uri} must require the admin token"
        );
    }

    node.close().await;
    Ok(())
}

/// Test-only credential injection never overrides a client-supplied header.
/// Spec: specs/operator-auth.md § "Token Verification"
#[tokio::test(flavor = "multi_thread")]
async fn explicit_credentials_stay_authoritative() -> anyhow::Result<()> {
    let node = TestNode::start().await?;
    let (name, value) = bearer("wrong");

    let response = node
        .app
        .clone()
        .oneshot({
            let mut request = get_request("/api/nodeInfo")?;
            request.headers_mut().insert(name, value);
            request
        })
        .await?;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let response = node
        .app
        .clone()
        .oneshot(get_request("/api/nodeInfo")?)
        .await?;
    assert_eq!(response.status(), StatusCode::OK);

    node.close().await;
    Ok(())
}

/// The 401 body is the shared `ErrorResponse` wire shape.
/// Spec: specs/operator-auth.md § "Token Verification" [OPAUTH-006]
#[tokio::test(flavor = "multi_thread")]
async fn unauthorized_body_matches_error_contract() -> anyhow::Result<()> {
    let node = TestNode::start().await?;

    let response = node
        .app_unauthed
        .clone()
        .oneshot(get_request("/api/nodeInfo")?)
        .await?;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        response
            .headers()
            .get("www-authenticate")
            .and_then(|v| v.to_str().ok()),
        Some("Bearer realm=\"kinhive\"")
    );
    let bytes = response.into_body().collect().await?.to_bytes();
    let body: serde_json::Value = serde_json::from_slice(&bytes)?;
    assert_eq!(body["error"], "unauthorized");

    node.close().await;
    Ok(())
}
