#[derive(Debug, Clone)]
pub struct StoredEntitlement {
    pub entitlement_id: String,
    pub issued_ticket_id: String,
    pub grantee_node_id: Option<String>,
    pub status: crate::ticket_policy::TicketStatus,
    pub max_uses: u64,
    pub use_count: u64,
    pub expires_at: Option<String>,
    /// Deadline for redeeming this entitlement's invite; `None` for entitlements
    /// issued before invites had a lifetime of their own.
    pub link_expires_at: Option<String>,
    pub created_at: String,
    pub cedar_policy: Option<String>,
    /// Terminal marker set once the enforcement sweep has cascade-revoked
    /// this entitlement's expiry.
    pub expiry_cascade_done: bool,
}
