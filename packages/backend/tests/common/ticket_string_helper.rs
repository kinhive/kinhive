use super::issue_ticket_helper::issue_ticket;
use crate::support::TestNode;

pub struct GeneratedTicket {
    /// The invite string (shinv1_…) used for joining.
    pub ticket: String,
    pub entitlement_id: String,
}

pub async fn generate_ticket(
    node: &TestNode,
    doc_id: &str,
    mode: &str,
) -> anyhow::Result<GeneratedTicket> {
    let json = issue_ticket(node, doc_id, mode).await?;
    let ticket = json["invite"].as_str().unwrap().to_owned();
    let entitlement_id = json["entitlements"][0]["entitlementId"]
        .as_str()
        .unwrap()
        .to_owned();
    Ok(GeneratedTicket {
        ticket,
        entitlement_id,
    })
}
