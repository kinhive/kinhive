#[derive(Debug, Clone)]
pub struct StoredEntitlement {
    pub entitlement_id: String,
    pub issued_ticket_id: String,
    pub grantee_node_id: Option<String>,
    pub status: crate::ticket_policy::TicketStatus,
    pub max_uses: u64,
    pub use_count: u64,
    pub expires_at: Option<String>,
    pub created_at: String,
    pub cedar_policy: Option<String>,
}
