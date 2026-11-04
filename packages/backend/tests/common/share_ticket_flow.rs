use http::StatusCode;
use tower::ServiceExt;

use super::support::{TestNode, json_body, post_json};

pub async fn create_share(
    node: &TestNode,
    name: &str,
    root_path: Option<&str>,
) -> anyhow::Result<serde_json::Value> {
    let body = serde_json::json!({ "name": name, "rootPath": root_path }).to_string();
    let resp = node
        .app
        .clone()
        .oneshot(post_json("/api/shareCreate", body)?)
        .await?;
    json_body(resp).await
}

/// Join a share via the invite-based `/api/invites/redeem` endpoint.
///
/// The `invite` parameter is the full invite string (e.g. `kinhive1_…`).
/// The `_entitlement_id` parameter is kept for signature compatibility but
/// is ignored — the entitlement is already embedded in the invite.
pub async fn join_share_raw(
    node: &TestNode,
    invite: &str,
    _entitlement_id: &str,
    root_path: Option<&str>,
) -> anyhow::Result<(StatusCode, serde_json::Value)> {
    let body = serde_json::json!({ "invite": invite, "rootPath": root_path }).to_string();
    let resp = node
        .app
        .clone()
        .oneshot(post_json("/api/invites/redeem", body)?)
        .await?;
    let status = resp.status();
    let json = json_body(resp).await?;
    Ok((status, json))
}
