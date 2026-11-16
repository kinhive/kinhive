//! Per-edge re-share capabilities.
//!
//! A re-share edge is the app-level capability a node grants a downstream peer
//! for one Space: it is deliberately independent of the iroh namespace
//! capability, so a node that joined a Space read-only can still hand a write
//! capability onward without ever holding the namespace secret.
//!
//! Spec: specs/authorization.md § "Transitive Re-Share Write Forward"

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use super::reducer::{DomainReducer, ReducerResult};

// ── Edge Capability ──────────────────────────────────────────────────────────

/// What a re-share edge allows its grantee to do in the Space.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub enum EdgeCapability {
    /// The grantee may read what the issuer serves.
    #[default]
    Read,
    /// The grantee may send write operations the issuer applies in its own
    /// mirror domain.
    Write,
}

impl EdgeCapability {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "Read",
            Self::Write => "Write",
        }
    }

    /// Whether this capability admits write-forward operations.
    pub fn allows_write(self) -> bool {
        matches!(self, Self::Write)
    }
}

impl fmt::Display for EdgeCapability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Error returned when a wire string is not a known edge capability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeCapabilityParseError {
    pub value: String,
}

impl fmt::Display for EdgeCapabilityParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown edge capability: {}", self.value)
    }
}

impl std::error::Error for EdgeCapabilityParseError {}

impl FromStr for EdgeCapability {
    type Err = EdgeCapabilityParseError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw {
            "Read" => Ok(Self::Read),
            "Write" => Ok(Self::Write),
            other => Err(EdgeCapabilityParseError {
                value: other.to_string(),
            }),
        }
    }
}

// ── Edge State ───────────────────────────────────────────────────────────────

/// A re-share edge: one Space, one downstream grantee, one capability.
///
/// An edge starts as an *offer* tied to the entitlement of an invite (the
/// grantee is not known yet) and is *bound* to the node that claims that
/// entitlement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReshareEdge {
    pub edge_id: String,
    pub space_id: String,
    pub capability: EdgeCapability,
    /// Local author identity recorded for changes that originate downstream of
    /// this edge.
    pub provenance_author: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entitlement_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grantee_node_id: Option<String>,
    /// Whether the edge is still live. Revocation is recorded, never deleted,
    /// so a revoked edge and an unknown edge stay distinguishable.
    pub active: bool,
}

impl ReshareEdge {
    /// Whether this edge admits write-forward operations from `grantee`.
    pub fn admits_write_from(&self, space_id: &str, grantee: &str) -> bool {
        self.active
            && self.capability.allows_write()
            && self.space_id == space_id
            && self.grantee_node_id.as_deref() == Some(grantee)
    }
}

/// Materialized state of every re-share edge this node has issued or offered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeState {
    pub edges: BTreeMap<String, ReshareEdge>,
}

impl EdgeState {
    pub fn empty() -> Self {
        Self {
            edges: BTreeMap::new(),
        }
    }

    pub fn get(&self, edge_id: &str) -> Option<&ReshareEdge> {
        self.edges.get(edge_id)
    }

    /// Live edges, newest id last.
    pub fn active_edges(&self) -> impl Iterator<Item = &ReshareEdge> {
        self.edges.values().filter(|edge| edge.active)
    }

    /// The live write edge this node granted `grantee` for `space_id`.
    pub fn write_edge_toward(&self, space_id: &str, grantee: &str) -> Option<&ReshareEdge> {
        self.active_edges()
            .find(|edge| edge.admits_write_from(space_id, grantee))
    }

    /// Every live edge this node granted `grantee` for `space_id`, whatever its
    /// capability.
    ///
    /// A grant removal withdraws what the issuer handed that peer for that
    /// Space, so it closes every edge there rather than only the write-capable
    /// one (AUTH-043).
    pub fn edges_toward(&self, space_id: &str, grantee: &str) -> Vec<&ReshareEdge> {
        self.active_edges()
            .filter(|edge| {
                edge.space_id == space_id && edge.grantee_node_id.as_deref() == Some(grantee)
            })
            .collect()
    }

    /// The edge an invite offer was recorded under, whichever state it is in.
    pub fn edge_for_entitlement(&self, entitlement_id: &str) -> Option<&ReshareEdge> {
        self.edges
            .values()
            .find(|edge| edge.entitlement_id.as_deref() == Some(entitlement_id))
    }
}

// ── Edge Events ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum EdgeEvent {
    /// An invite issued with an edge capability; the grantee is not known yet.
    EdgeOffered {
        edge_id: String,
        space_id: String,
        capability: EdgeCapability,
        provenance_author: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entitlement_id: Option<String>,
    },
    /// The offered edge was bound to the node that claimed its entitlement.
    EdgeBound {
        edge_id: String,
        grantee_node_id: String,
    },
    /// The edge capability was changed after issuance.
    EdgeCapabilityUpdated {
        edge_id: String,
        capability: EdgeCapability,
    },
    /// The edge was revoked; it never admits another operation.
    EdgeRevoked { edge_id: String },
    /// A downstream write was applied locally on this node.
    DownstreamWriteApplied {
        edge_id: String,
        relative_path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content_hash: Option<String>,
        /// The edge's provenance author: the local identity this change is
        /// recorded against.
        author: String,
    },
    /// A downstream-origin write was republished into the shared namespace.
    UpstreamWriteRepublished {
        edge_id: String,
        relative_path: String,
    },
    /// Unknown event from a newer protocol version.
    #[serde(other)]
    Unknown,
}

// ── Edge Effects ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EdgeEffect {
    RecordActivity { kind: String, detail: String },
}

// ── Edge Reducer Error ───────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeReducerError {
    pub message: String,
}

impl fmt::Display for EdgeReducerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "edge reducer error: {}", self.message)
    }
}

impl std::error::Error for EdgeReducerError {}

// ── Reducer Implementation ───────────────────────────────────────────────────

pub struct EdgeReducer;

impl EdgeReducer {
    fn unknown_edge(edge_id: &str) -> EdgeReducerError {
        EdgeReducerError {
            message: format!("edge {edge_id} has not been offered"),
        }
    }
}

impl DomainReducer for EdgeReducer {
    type State = EdgeState;
    type Event = EdgeEvent;
    type Effect = EdgeEffect;
    type Error = EdgeReducerError;

    fn reduce(
        state: &EdgeState,
        event: &EdgeEvent,
    ) -> ReducerResult<EdgeState, EdgeEffect, EdgeReducerError> {
        match event {
            EdgeEvent::EdgeOffered {
                edge_id,
                space_id,
                capability,
                provenance_author,
                entitlement_id,
            } => {
                if state.edges.contains_key(edge_id) {
                    return Ok((state.clone(), vec![]));
                }
                let mut edges = state.edges.clone();
                edges.insert(
                    edge_id.clone(),
                    ReshareEdge {
                        edge_id: edge_id.clone(),
                        space_id: space_id.clone(),
                        capability: *capability,
                        provenance_author: provenance_author.clone(),
                        entitlement_id: entitlement_id.clone(),
                        grantee_node_id: None,
                        active: true,
                    },
                );
                Ok((
                    EdgeState { edges },
                    vec![EdgeEffect::RecordActivity {
                        kind: "EdgeOffered".into(),
                        detail: format!("edge={edge_id} space={space_id} capability={capability}"),
                    }],
                ))
            }

            EdgeEvent::EdgeBound {
                edge_id,
                grantee_node_id,
            } => {
                let mut edges = state.edges.clone();
                let Some(edge) = edges.get_mut(edge_id) else {
                    return Err(Self::unknown_edge(edge_id));
                };
                edge.grantee_node_id = Some(grantee_node_id.clone());
                Ok((
                    EdgeState { edges },
                    vec![EdgeEffect::RecordActivity {
                        kind: "EdgeBound".into(),
                        detail: format!("edge={edge_id} grantee={grantee_node_id}"),
                    }],
                ))
            }

            EdgeEvent::EdgeCapabilityUpdated {
                edge_id,
                capability,
            } => {
                let mut edges = state.edges.clone();
                let Some(edge) = edges.get_mut(edge_id) else {
                    return Err(Self::unknown_edge(edge_id));
                };
                edge.capability = *capability;
                Ok((
                    EdgeState { edges },
                    vec![EdgeEffect::RecordActivity {
                        kind: "EdgeCapabilityUpdated".into(),
                        detail: format!("edge={edge_id} capability={capability}"),
                    }],
                ))
            }

            EdgeEvent::EdgeRevoked { edge_id } => {
                let mut edges = state.edges.clone();
                let Some(edge) = edges.get_mut(edge_id) else {
                    return Err(Self::unknown_edge(edge_id));
                };
                edge.active = false;
                Ok((
                    EdgeState { edges },
                    vec![EdgeEffect::RecordActivity {
                        kind: "EdgeRevoked".into(),
                        detail: format!("edge={edge_id}"),
                    }],
                ))
            }

            EdgeEvent::DownstreamWriteApplied {
                edge_id,
                relative_path,
                author,
                ..
            } => Ok((
                state.clone(),
                vec![EdgeEffect::RecordActivity {
                    kind: "DownstreamWriteApplied".into(),
                    detail: format!("edge={edge_id} path={relative_path} author={author}"),
                }],
            )),

            EdgeEvent::UpstreamWriteRepublished {
                edge_id,
                relative_path,
            } => Ok((
                state.clone(),
                vec![EdgeEffect::RecordActivity {
                    kind: "UpstreamWriteRepublished".into(),
                    detail: format!("edge={edge_id} path={relative_path}"),
                }],
            )),

            EdgeEvent::Unknown => {
                tracing::warn!("skipping unknown EdgeEvent variant");
                Ok((state.clone(), vec![]))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered(edge_id: &str, capability: EdgeCapability) -> EdgeEvent {
        EdgeEvent::EdgeOffered {
            edge_id: edge_id.into(),
            space_id: "space-a".into(),
            capability,
            provenance_author: "author-b".into(),
            entitlement_id: Some("ent-1".into()),
        }
    }

    fn folded(events: &[EdgeEvent]) -> EdgeState {
        let mut state = EdgeState::empty();
        for event in events {
            let (next, _) = EdgeReducer::reduce(&state, event).expect("edge event reduces");
            state = next;
        }
        state
    }

    #[test]
    fn an_offer_alone_admits_nothing() {
        let state = folded(&[offered("edge-1", EdgeCapability::Write)]);
        let edge = state.get("edge-1").expect("edge recorded");
        assert_eq!(edge.capability, EdgeCapability::Write);
        assert!(edge.grantee_node_id.is_none());
        assert!(state.write_edge_toward("space-a", "node-c").is_none());
    }

    #[test]
    fn a_bound_write_edge_admits_its_grantee_for_its_space_only() {
        let state = folded(&[
            offered("edge-1", EdgeCapability::Write),
            EdgeEvent::EdgeBound {
                edge_id: "edge-1".into(),
                grantee_node_id: "node-c".into(),
            },
        ]);
        assert!(state.write_edge_toward("space-a", "node-c").is_some());
        assert!(state.write_edge_toward("space-b", "node-c").is_none());
        assert!(state.write_edge_toward("space-a", "node-d").is_none());
    }

    #[test]
    fn a_read_edge_never_admits_a_write() {
        let state = folded(&[
            offered("edge-1", EdgeCapability::Read),
            EdgeEvent::EdgeBound {
                edge_id: "edge-1".into(),
                grantee_node_id: "node-c".into(),
            },
        ]);
        assert!(state.write_edge_toward("space-a", "node-c").is_none());
    }

    #[test]
    fn revocation_closes_the_edge_and_keeps_it_recorded() {
        let state = folded(&[
            offered("edge-1", EdgeCapability::Write),
            EdgeEvent::EdgeBound {
                edge_id: "edge-1".into(),
                grantee_node_id: "node-c".into(),
            },
            EdgeEvent::EdgeRevoked {
                edge_id: "edge-1".into(),
            },
        ]);
        assert!(state.write_edge_toward("space-a", "node-c").is_none());
        assert_eq!(state.get("edge-1").map(|edge| edge.active), Some(false));
    }

    /// A grant removal withdraws every edge this node issued toward the
    /// grantee for that Space, whatever the capability, and nothing else.
    #[test]
    fn edges_toward_finds_every_live_edge_for_one_grantee_and_space() {
        let state = folded(&[
            offered("edge-1", EdgeCapability::Write),
            EdgeEvent::EdgeBound {
                edge_id: "edge-1".into(),
                grantee_node_id: "node-c".into(),
            },
            offered("edge-2", EdgeCapability::Read),
            EdgeEvent::EdgeBound {
                edge_id: "edge-2".into(),
                grantee_node_id: "node-c".into(),
            },
        ]);

        let ids: Vec<&str> = state
            .edges_toward("space-a", "node-c")
            .into_iter()
            .map(|edge| edge.edge_id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec!["edge-1", "edge-2"],
            "both capabilities are withdrawn by one grant removal"
        );
        assert!(
            state.edges_toward("space-b", "node-c").is_empty(),
            "another Space's edges are untouched"
        );
        assert!(
            state.edges_toward("space-a", "node-d").is_empty(),
            "another peer's edges are untouched"
        );
    }

    #[test]
    fn an_entitlement_resolves_to_its_offered_edge() {
        let state = folded(&[offered("edge-1", EdgeCapability::Write)]);
        assert_eq!(
            state
                .edge_for_entitlement("ent-1")
                .map(|edge| edge.edge_id.as_str()),
            Some("edge-1")
        );
        assert!(state.edge_for_entitlement("ent-2").is_none());
    }

    #[test]
    fn binding_an_unoffered_edge_is_an_error() {
        let error = EdgeReducer::reduce(
            &EdgeState::empty(),
            &EdgeEvent::EdgeBound {
                edge_id: "edge-missing".into(),
                grantee_node_id: "node-c".into(),
            },
        )
        .expect_err("binding an unknown edge fails");
        assert!(error.message.contains("edge-missing"));
    }

    #[test]
    fn capability_round_trips_through_its_wire_string() {
        for capability in [EdgeCapability::Read, EdgeCapability::Write] {
            assert_eq!(
                capability.as_str().parse::<EdgeCapability>().ok(),
                Some(capability)
            );
        }
        assert!("Admin".parse::<EdgeCapability>().is_err());
        assert_eq!(EdgeCapability::default(), EdgeCapability::Read);
    }
}
