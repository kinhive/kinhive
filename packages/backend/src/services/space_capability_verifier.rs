//! Application implementation of [`kinhive_protocol::CapabilityVerifier`] backed
//! by the event-sourced peer-grant projection (`SqliteTicketStore`).
//!
//! Spec: specs/authorization.md § "Space Protocol Capability Gate" [AUTH-044]

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use kinhive_protocol::{
    CAPABILITY_WIRE_V0, Capability, CapabilityError, CapabilityVerifier, SpaceCapability, Verified,
};

use crate::store::peer_grant_store::GrantCapability;
use crate::store::ticket_store::SqliteTicketStore;

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Verifies [`Capability`] presentations against projected peer grants in
/// [`SqliteTicketStore`], failing closed on store errors (`AUTH-009`).
#[derive(Clone)]
pub struct StoreCapabilityVerifier {
    ticket_store: Arc<SqliteTicketStore>,
    clock: fn() -> u64,
}

impl std::fmt::Debug for StoreCapabilityVerifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreCapabilityVerifier").finish()
    }
}

impl StoreCapabilityVerifier {
    pub fn new(ticket_store: Arc<SqliteTicketStore>) -> Self {
        Self {
            ticket_store,
            clock: unix_now_secs,
        }
    }

    pub fn with_clock(ticket_store: Arc<SqliteTicketStore>, clock: fn() -> u64) -> Self {
        Self {
            ticket_store,
            clock,
        }
    }
}

impl CapabilityVerifier for StoreCapabilityVerifier {
    async fn verify(
        &self,
        cap: &Capability,
        peer: &iroh::PublicKey,
    ) -> Result<Verified, CapabilityError> {
        if cap.version != CAPABILITY_WIRE_V0 {
            return Err(CapabilityError::UnsupportedVersion(cap.version));
        }
        if &cap.holder != peer.as_bytes() {
            return Err(CapabilityError::WrongPeer);
        }
        let now_unix_secs = (self.clock)();
        if let Some(expires_at_unix_secs) = cap.expires_at_unix_secs
            && now_unix_secs >= expires_at_unix_secs
        {
            return Err(CapabilityError::Expired {
                expires_at_unix_secs,
                now_unix_secs,
            });
        }

        let peer_id = peer.to_string();
        let grants = self
            .ticket_store
            .projected_peer_grants_for_node(&peer_id)
            .await
            .map_err(|err| {
                tracing::warn!(
                    peer = %peer_id,
                    error = %err,
                    "store lookup failed during Space capability verification; failing closed"
                );
                CapabilityError::VerifierUnavailable
            })?;

        let target_share_id = cap.space.to_string();
        let Some(grant) = grants.iter().find(|g| g.share_id == target_share_id) else {
            return Err(CapabilityError::Revoked);
        };

        let granted_kind = match grant.capability {
            GrantCapability::Read => SpaceCapability::Read,
            GrantCapability::Write => SpaceCapability::Write,
        };

        let satisfies = matches!(
            (granted_kind, cap.kind),
            (SpaceCapability::Write, _) | (SpaceCapability::Read, SpaceCapability::Read)
        );
        if !satisfies {
            return Err(CapabilityError::InsufficientCapability {
                required: cap.kind,
                actual: granted_kind,
            });
        }

        Ok(Verified::from_verified(cap, *peer))
    }
}
