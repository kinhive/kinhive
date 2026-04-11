use axum::body::Body;
use http::Request;
use tower::ServiceExt;

use crate::support::{TestNode, json_body};

pub async fn list_shares(node: &TestNode) -> anyhow::Result<serde_json::Value> {
    let resp = node
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/sharesList")
                .body(Body::empty())?,
        )
        .await?;
    json_body(resp).await
}
