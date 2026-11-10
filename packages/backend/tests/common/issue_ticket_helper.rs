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
    let body = serde_json::json!({ "spaceId": doc_id, "linkTtlSecs": 3600 }).to_string();
    let resp = node
        .app
        .clone()
        .oneshot(post_json("/api/invites/create", body)?)
        .await?;
    json_body(resp).await
}

/// Issue an invite with an explicit constraint set (raw JSON array string).
pub async fn issue_ticket_with_constraints(
    node: &TestNode,
    doc_id: &str,
    constraints_json: &str,
) -> anyhow::Result<serde_json::Value> {
    let constraints: serde_json::Value = serde_json::from_str(constraints_json)?;
    // A link may not outlive its access, so an explicit access window caps it.
    let link_ttl_secs = constraints
        .as_array()
        .into_iter()
        .flatten()
        .find(|constraint| constraint["type"] == "expires_after")
        .and_then(|constraint| constraint["durationSecs"].as_u64())
        .filter(|ttl| *ttl > 0)
        .unwrap_or(3600)
        .min(3600);
    let body = serde_json::json!({
        "spaceId": doc_id,
        "linkTtlSecs": link_ttl_secs,
        "constraints": constraints,
    })
    .to_string();
    let resp = node
        .app
        .clone()
        .oneshot(post_json("/api/invites/create", body)?)
        .await?;
    json_body(resp).await
}
