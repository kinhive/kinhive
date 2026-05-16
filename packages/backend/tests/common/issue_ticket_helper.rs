use tower::ServiceExt;

use super::support::{TestNode, json_body, post_json};

/// Issue an invite for a share via the `/api/invites/create` endpoint.
///
/// Returns a JSON value with `invite`, `entitlementId`, `createdAt`.
pub async fn issue_ticket(
    node: &TestNode,
    doc_id: &str,
    _mode: &str,
) -> anyhow::Result<serde_json::Value> {
    let body = serde_json::json!({ "spaceId": doc_id }).to_string();
    let resp = node
        .app
        .clone()
        .oneshot(post_json("/api/invites/create", body)?)
        .await?;
    json_body(resp).await
}
