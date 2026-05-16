use axum::body::Body;
use http::{Request, StatusCode};
use tower::ServiceExt;

use super::support::{TestNode, json_body};

pub async fn get_sync_progress(
    node: &TestNode,
    share_id: &str,
) -> anyhow::Result<Option<serde_json::Value>> {
    let resp = node
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/shareSyncProgress?shareId={}",
                    share_id.replace('/', "%2F")
                ))
                .body(Body::empty())?,
        )
        .await?;
    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    Ok(Some(json_body(resp).await?))
}
