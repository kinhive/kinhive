use serde::{Deserialize, Serialize};

use super::edge_reducer::EdgeEvent;
use super::grant_reducer::GrantEvent;
use super::peer_reducer::PeerEvent;
use super::space_v2_reducer::V2Event;
use super::sync_reducer::SyncEvent;
use super::ticket_reducer::TicketEvent;
use super::trust_reducer::TrustEvent;

/// Unified domain event envelope for cross-domain event routing.
///
/// This wraps the domain-specific event types with metadata needed
/// for the event store (stream_id, event_type string).
///
/// The grant variant carries a signed window, which is larger than every other
/// payload; one event batch holds a handful, so the envelope keeps the value
/// inline rather than boxing a control-plane artefact behind an allocation.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DomainEvent {
    Ticket {
        ticket_id: String,
        event: TicketEvent,
    },
    Peer {
        node_id: String,
        event: PeerEvent,
    },
    Sync {
        share_id: String,
        event: SyncEvent,
    },
    Trust {
        /// Stream key: "{granter_node_id}:{grantee_node_id}"
        trust_pair_id: String,
        event: TrustEvent,
    },
    Edge {
        /// Stream key: the re-share edge id.
        edge_id: String,
        event: EdgeEvent,
    },
    Grant {
        /// Stream key: the grant id.
        grant_id: String,
        event: GrantEvent,
    },
    SpaceV2 {
        /// Stream key: the owned v2 Space id (`K`).
        space_id: String,
        event: V2Event,
    },
}

impl DomainEvent {
    /// Returns the stream_id for the event store.
    pub fn stream_id(&self) -> String {
        match self {
            Self::Ticket { ticket_id, .. } => format!("ticket:{ticket_id}"),
            Self::Peer { node_id, .. } => format!("peer:{node_id}"),
            Self::Sync { share_id, .. } => format!("sync:{share_id}"),
            Self::Trust { trust_pair_id, .. } => format!("trust:{trust_pair_id}"),
            Self::Edge { edge_id, .. } => format!("edge:{edge_id}"),
            Self::Grant { grant_id, .. } => format!("grant:{grant_id}"),
            Self::SpaceV2 { space_id, .. } => format!("spacev2:{space_id}"),
        }
    }

    /// Returns the event_type string for the event store.
    pub fn event_type(&self) -> &'static str {
        match self {
            Self::Ticket { event, .. } => match event {
                TicketEvent::Issued { .. } => "TicketIssued",
                TicketEvent::EntitlementCreated { .. } => "EntitlementCreated",
                TicketEvent::EntitlementClaimed { .. } => "EntitlementClaimed",
                TicketEvent::EntitlementRevoked { .. } => "EntitlementRevoked",
                TicketEvent::EntitlementExpired { .. } => "EntitlementExpired",
                TicketEvent::ConsumerBound { .. } => "ConsumerBound",
                TicketEvent::ConstraintsUpdated { .. } => "ConstraintsUpdated",
                TicketEvent::Revoked => "TicketRevoked",
                TicketEvent::Expired => "TicketExpired",
                TicketEvent::ReIssued { .. } => "TicketReIssued",
                TicketEvent::Unknown => "Unknown",
            },
            Self::Peer { event, .. } => match event {
                PeerEvent::GrantCreated { .. } => "GrantCreated",
                PeerEvent::GrantRevoked { .. } => "GrantRevoked",
                PeerEvent::AllGrantsRevoked { .. } => "AllGrantsRevoked",
                PeerEvent::Whitelisted { .. } => "PeerWhitelisted",
                PeerEvent::WhitelistRevoked { .. } => "PeerWhitelistRevoked",
                PeerEvent::Labelled { .. } => "PeerLabelled",
                PeerEvent::Unknown => "Unknown",
            },
            Self::Sync { event, .. } => match event {
                SyncEvent::WatcherStarted { .. } => "WatcherStarted",
                SyncEvent::WatcherStopped { .. } => "WatcherStopped",
                SyncEvent::ReadSyncStarted { .. } => "ReadSyncStarted",
                SyncEvent::ReadSyncStopped { .. } => "ReadSyncStopped",
                SyncEvent::ProgressUpdated { .. } => "SyncProgressUpdated",
                SyncEvent::AllStopped { .. } => "AllSyncStopped",
                SyncEvent::Unknown => "Unknown",
            },
            Self::Trust { event, .. } => match event {
                TrustEvent::SpaceTrustGranted { .. } => "SpaceTrustGranted",
                TrustEvent::SpaceTrustUpdated { .. } => "SpaceTrustUpdated",
                TrustEvent::SpaceTrustRevoked { .. } => "SpaceTrustRevoked",
                TrustEvent::BundleTrustGranted { .. } => "BundleTrustGranted",
                TrustEvent::NewSpaceDefaultSet { .. } => "NewSpaceDefaultSet",
                TrustEvent::Unknown => "Unknown",
            },
            Self::Edge { event, .. } => match event {
                EdgeEvent::EdgeOffered { .. } => "EdgeOffered",
                EdgeEvent::EdgeBound { .. } => "EdgeBound",
                EdgeEvent::EdgeCapabilityUpdated { .. } => "EdgeCapabilityUpdated",
                EdgeEvent::EdgeRevoked { .. } => "EdgeRevoked",
                EdgeEvent::DownstreamWriteApplied { .. } => "DownstreamWriteApplied",
                EdgeEvent::UpstreamWriteRepublished { .. } => "UpstreamWriteRepublished",
                EdgeEvent::Unknown => "Unknown",
            },
            Self::Grant { event, .. } => match event {
                GrantEvent::Created { .. } => "GrantRecordCreated",
                GrantEvent::DeviceCertified { .. } => "GrantDeviceCertified",
                GrantEvent::WindowIssued { .. } => "GrantWindowIssued",
                GrantEvent::Closed { .. } => "GrantClosed",
                GrantEvent::Unknown => "Unknown",
            },
            Self::SpaceV2 { event, .. } => match event {
                V2Event::EngineChosen { .. } => "V2EngineChosen",
                V2Event::DeviceCertified { .. } => "V2DeviceCertified",
                V2Event::TermCertified { .. } => "V2TermCertified",
                V2Event::KeyEpochCreated { .. } => "V2KeyEpochCreated",
                V2Event::KeyReleased { .. } => "V2KeyReleased",
                V2Event::EnvelopeSealed { .. } => "V2EnvelopeSealed",
                V2Event::EnvelopeSetPublished { .. } => "V2EnvelopeSetPublished",
                V2Event::K2Toggled { .. } => "V2K2Toggled",
                V2Event::HeadSigned { .. } => "V2HeadSigned",
                V2Event::Compacted { .. } => "V2Compacted",
                V2Event::ServingToggled { .. } => "V2ServingToggled",
                V2Event::Joined { .. } => "V2Joined",
                V2Event::HeadAccepted { .. } => "V2HeadAccepted",
                V2Event::Purged { .. } => "V2Purged",
                V2Event::Unknown => "Unknown",
            },
        }
    }

    /// Serialize the inner event to JSON for the event store payload.
    pub fn payload_json(&self) -> String {
        match self {
            Self::Ticket { event, .. } => serde_json::to_string(event).unwrap_or_default(),
            Self::Peer { event, .. } => serde_json::to_string(event).unwrap_or_default(),
            Self::Sync { event, .. } => serde_json::to_string(event).unwrap_or_default(),
            Self::Trust { event, .. } => serde_json::to_string(event).unwrap_or_default(),
            Self::Edge { event, .. } => serde_json::to_string(event).unwrap_or_default(),
            Self::Grant { event, .. } => serde_json::to_string(event).unwrap_or_default(),
            Self::SpaceV2 { event, .. } => serde_json::to_string(event).unwrap_or_default(),
        }
    }
}
