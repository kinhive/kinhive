//! Events and reducer for an owned v2 Space.
//!
//! One stream per owned v2 Space: `spacev2:{space_id}`. The stream records the
//! birth-time engine choice, the owner device and term certificates, every
//! signed manifest head, the key-epoch history (numbers only — secret bytes
//! live in the key store, never in an event payload), key releases, K2
//! envelopes, compaction and the serving toggle. The reducer is pure; the
//! service materializes a space by folding its stream.

use iroh::EndpointAddr;
use kinhive_protocol::{DeviceCertificate, SignedHead, TermCertificate};
use serde::{Deserialize, Serialize};

use super::reducer::ReducerResult;

/// One event on a `spacev2:{space_id}` stream.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum V2Event {
    /// The Space exists, with its engine fixed at birth.
    EngineChosen {
        name: String,
        root_path: Option<String>,
        owner_node: String,
        created_at: String,
    },
    /// The owner device, certified by the Space key `K`.
    DeviceCertified { certificate: DeviceCertificate },
    /// The sequencing device at term 1, certified by `K`.
    TermCertified { certificate: TermCertificate },
    /// A key epoch was created. `cause` is `creation`, `read-revocation` or
    /// `scheduled`.
    KeyEpochCreated { epoch: u64, cause: String },
    /// A K1 key release was served to a holder for one epoch.
    KeyReleased {
        grant_id: String,
        epoch: u64,
        holder: String,
    },
    /// A K2 envelope was sealed for one holder's lookup key at one epoch.
    EnvelopeSealed { epoch: u64, lookup: String },
    /// The K2 envelope set for one epoch was published as a blob.
    EnvelopeSetPublished { epoch: u64, blob_hash: String },
    /// The per-Space K2 option was switched.
    K2Toggled { enabled: bool },
    /// One signed manifest head.
    HeadSigned { head: SignedHead },
    /// Compaction to a checkpoint head: page sets older than the checkpoint
    /// head were dropped; every head is kept.
    Compacted { checkpoint_seq: u64 },
    /// The holder-side serving toggle for this Space was switched.
    ServingToggled { serving: bool },
    /// The holder joined this Space: the owner's address, the grant whose
    /// window was claimed and the optional mirror root.
    Joined {
        owner_addr: EndpointAddr,
        grant_id: String,
        root_path: Option<String>,
    },
    /// The holder accepted a signed head as its newest held head.
    HeadAccepted { head: SignedHead },
    /// The Space was purged: its Space secret and every epoch key were
    /// destroyed. `epochs` is the list of key epochs that existed.
    Purged { epochs: Vec<u64> },
    /// Unknown event from a newer release.
    #[serde(other)]
    Unknown,
}

/// A failure to apply a v2 Space event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct V2ReducerError {
    pub message: String,
}

impl std::fmt::Display for V2ReducerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "space v2 reducer error: {}", self.message)
    }
}

impl std::error::Error for V2ReducerError {}

/// One key release served to a holder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyReleaseRecord {
    pub grant_id: String,
    pub epoch: u64,
    pub holder: String,
}

/// One sealed K2 envelope record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvelopeRecord {
    pub epoch: u64,
    pub lookup: String,
}

/// The materialized state of one owned v2 Space stream.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct V2State {
    pub engine: Option<String>,
    pub name: String,
    pub root_path: Option<String>,
    pub owner_node: String,
    pub created_at: String,
    pub device_certificate: Option<DeviceCertificate>,
    pub term_certificate: Option<TermCertificate>,
    /// Every retained head, in sequence order.
    pub heads: Vec<SignedHead>,
    /// The current key epoch number.
    pub key_epoch: u64,
    /// Key epoch numbers this Space has created, in order.
    pub key_epochs: Vec<u64>,
    pub releases: Vec<KeyReleaseRecord>,
    pub envelopes: Vec<EnvelopeRecord>,
    pub envelope_sets: Vec<(u64, String)>,
    pub k2: bool,
    pub compaction_checkpoint: Option<u64>,
    pub serving: bool,
    pub purged: bool,
    /// Holder-side: the persisted join of this Space.
    pub join: Option<JoinedSpace>,
    /// Holder-side: the newest accepted signed head.
    pub held_head: Option<SignedHead>,
}

/// The persisted join of a holder into an owned v2 Space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinedSpace {
    pub owner_addr: EndpointAddr,
    pub grant_id: String,
    pub root_path: Option<String>,
}

impl V2State {
    pub fn empty() -> Self {
        Self::default()
    }

    /// Whether this stream names an owned v2 Space.
    pub fn is_v2(&self) -> bool {
        self.engine.as_deref() == Some("v2")
    }

    /// The newest head, by `(term, seq)`.
    pub fn latest_head(&self) -> Option<&SignedHead> {
        self.heads.iter().max_by_key(|head| {
            let body = head.body();
            (body.term, body.seq)
        })
    }

    /// The revoked grant ids of the newest head.
    pub fn denied_grants(&self) -> Vec<[u8; 16]> {
        self.latest_head()
            .map(|head| head.body().denied_grants.as_slice().to_vec())
            .unwrap_or_default()
    }

    /// The keyed node hashes of the newest head's byte-plane deny register.
    pub fn denied_nodes(&self) -> Vec<[u8; 32]> {
        self.latest_head()
            .map(|head| head.body().denied_nodes.as_slice().to_vec())
            .unwrap_or_default()
    }

    /// Whether a K1 release was ever served to `grant_id`.
    pub fn released_to(&self, grant_id: &str) -> bool {
        self.releases
            .iter()
            .any(|release| release.grant_id == grant_id)
    }
}

/// The pure reducer for a v2 Space stream.
pub struct V2Reducer;

impl V2Reducer {
    pub fn apply(state: &V2State, event: &V2Event) -> ReducerResult<V2State, (), V2ReducerError> {
        let mut next = state.clone();
        match event {
            V2Event::EngineChosen {
                name,
                root_path,
                owner_node,
                created_at,
            } => {
                next.engine = Some("v2".to_owned());
                next.name = name.clone();
                next.root_path = root_path.clone();
                next.owner_node = owner_node.clone();
                next.created_at = created_at.clone();
            }
            V2Event::DeviceCertified { certificate } => {
                next.device_certificate = Some(certificate.clone());
            }
            V2Event::TermCertified { certificate } => {
                next.term_certificate = Some(certificate.clone());
            }
            V2Event::KeyEpochCreated { epoch, .. } => {
                if !next.key_epochs.contains(epoch) {
                    next.key_epochs.push(*epoch);
                }
                if *epoch > next.key_epoch {
                    next.key_epoch = *epoch;
                }
            }
            V2Event::KeyReleased {
                grant_id,
                epoch,
                holder,
            } => {
                let record = KeyReleaseRecord {
                    grant_id: grant_id.clone(),
                    epoch: *epoch,
                    holder: holder.clone(),
                };
                if !next.releases.contains(&record) {
                    next.releases.push(record);
                }
            }
            V2Event::EnvelopeSealed { epoch, lookup } => {
                let record = EnvelopeRecord {
                    epoch: *epoch,
                    lookup: lookup.clone(),
                };
                if !next.envelopes.contains(&record) {
                    next.envelopes.push(record);
                }
            }
            V2Event::EnvelopeSetPublished { epoch, blob_hash } => {
                next.envelope_sets.push((*epoch, blob_hash.clone()));
            }
            V2Event::K2Toggled { enabled } => {
                next.k2 = *enabled;
            }
            V2Event::HeadSigned { head } => {
                let body = head.body();
                let duplicate = next.heads.iter().any(|existing| {
                    let existing = existing.body();
                    existing.term == body.term
                        && existing.seq == body.seq
                        && existing.root == body.root
                });
                if !duplicate {
                    next.heads.push(head.clone());
                }
                if body.key_epoch > next.key_epoch {
                    next.key_epoch = body.key_epoch;
                }
            }
            V2Event::Compacted { checkpoint_seq } => {
                next.compaction_checkpoint = Some(*checkpoint_seq);
            }
            V2Event::ServingToggled { serving } => {
                next.serving = *serving;
            }
            V2Event::Joined {
                owner_addr,
                grant_id,
                root_path,
            } => {
                next.engine = Some("v2".to_owned());
                next.owner_node = owner_addr.id.to_string();
                next.join = Some(JoinedSpace {
                    owner_addr: owner_addr.clone(),
                    grant_id: grant_id.clone(),
                    root_path: root_path.clone(),
                });
            }
            V2Event::HeadAccepted { head } => {
                let newest = next
                    .held_head
                    .as_ref()
                    .map(|held| (held.body().term, held.body().seq));
                let incoming = (head.body().term, head.body().seq);
                if newest.is_none_or(|newest| incoming >= newest) {
                    next.held_head = Some(head.clone());
                }
            }
            V2Event::Purged { .. } => {
                next.purged = true;
            }
            V2Event::Unknown => {}
        }
        Ok((next, Vec::new()))
    }
}
