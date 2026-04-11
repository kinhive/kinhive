use axum::body::Body;
use http::Request;
use tower::ServiceExt;

use crate::support::{TestNode, json_body};

pub async fn list_share_peers(
    node: &TestNode,
    share_id: &str,
) -> anyhow::Result<serde_json::Value> {
    let resp = node
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/sharePeers?shareId={}", share_id))
                .body(Body::empty())?,
        )
        .await?;
    json_body(resp).await
}
