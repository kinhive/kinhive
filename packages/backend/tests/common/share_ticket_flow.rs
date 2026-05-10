use http::StatusCode;
use tower::ServiceExt;

use crate::support::{TestNode, json_body, post_json};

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

pub async fn join_share_raw(
    node: &TestNode,
    ticket: &str,
    entitlement_id: &str,
    root_path: Option<&str>,
) -> anyhow::Result<(StatusCode, serde_json::Value)> {
    let combined = format!("{ticket}#{entitlement_id}");
    let body = serde_json::json!({ "ticket": combined, "rootPath": root_path }).to_string();
    let resp = node
        .app
        .clone()
        .oneshot(post_json("/api/shareJoin", body)?)
        .await?;
    let status = resp.status();
    let json = json_body(resp).await?;
    Ok((status, json))
}
