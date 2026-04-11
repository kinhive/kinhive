use super::issue_ticket_helper::issue_ticket;
use crate::support::TestNode;

pub async fn generate_ticket(node: &TestNode, doc_id: &str, mode: &str) -> anyhow::Result<String> {
    let json = issue_ticket(node, doc_id, mode).await?;
    Ok(json["ticket"].as_str().unwrap().to_owned())
}
