use tower::ServiceExt;

use crate::support::{TestNode, json_body, post_json};

/// Issue an invite for a share via the `/api/invites/create` endpoint.
///
/// Returns a JSON value with `invite`, `entitlementId`, `createdAt`, and
/// a compatibility `entitlements` array for callers that destructure it.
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
    let mut result = json_body(resp).await?;
    // Provide a compatibility `entitlements` array for callers that access
    // `result["entitlements"][0]["entitlementId"]`.
    if let Some(ent_id) = result.get("entitlementId").and_then(|v| v.as_str()) {
        result["entitlements"] = serde_json::json!([{ "entitlementId": ent_id.to_owned() }]);
    }
    Ok(result)
}
