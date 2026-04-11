use tower::ServiceExt;

use crate::support::{TestNode, json_body, post_json};

pub async fn issue_ticket(
    node: &TestNode,
    doc_id: &str,
    mode: &str,
) -> anyhow::Result<serde_json::Value> {
    let body = serde_json::json!({ "docId": doc_id, "mode": mode }).to_string();
    let resp = node
        .app
        .clone()
        .oneshot(post_json("/api/shareTicket", body)?)
        .await?;
    json_body(resp).await
}
