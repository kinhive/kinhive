//! The deny-input snapshot the Space control plane verifies against.
//!
//! One read model implements [`DenyView`]. It is rebuilt from the owner's grant
//! streams before the router accepts connections, updated when a removal batch
//! is appended, and it fails closed: until a rebuild succeeds every window is
//! refused, and a rebuild that cannot read the event store refuses startup.
//!
//! The snapshot holds three projections:
//!
//! - a keyed deny set: a closed grant, a closed line, a revoked window and a
//!   retired owner device, each with the second it may be pruned at;
//! - each live grant's current epoch, so a window of an older (or newer) epoch
//!   is refused;
//! - a by-node projection, labelled `input=revocation-projection`, which the
//!   byte-plane shadow reads as the closest available stand-in for a signed
//!   head's `denied` projection.
//!
//! Spec: specs/authorization.md § "Space Control Plane"

use std::collections::{BTreeMap, BTreeSet};
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Result;
use iroh::EndpointId;

use crate::store::ticket_store::SqliteTicketStore;
use kinhive_protocol::{DenyKey, DenyView};

/// The in-memory deny inputs of this node.
#[derive(Debug, Default)]
pub struct DenySnapshot {
    /// One entry per deny key, with the second it may be pruned at. An entry
    /// remains a denial until then: the verifier accepts a window until
    /// `expiry + skew`, so the entry must outlive that.
    denials: RwLock<BTreeMap<DenyKey, u64>>,
    /// Each live grant's current epoch.
    epochs: RwLock<BTreeMap<[u8; 16], u64>>,
    /// A denied grant's `(node_id, share_id)`, kept so the by-node projection
    /// can answer without a second store read.
    denied_grants: RwLock<BTreeMap<[u8; 16], (String, String)>>,
    /// Whether a rebuild has completed. Until it has, nothing is admitted.
    loaded: AtomicBool,
}

impl DenySnapshot {
    /// An unloaded snapshot: it denies every window until [`Self::rebuild`]
    /// succeeds.
    pub fn new() -> Self {
        Self::default()
    }

    /// A snapshot that answers as a loaded, empty node does.
    ///
    /// Test support only: a production node always rebuilds from its store.
    pub fn loaded_empty() -> Self {
        let snapshot = Self::default();
        snapshot.loaded.store(true, Ordering::SeqCst);
        snapshot
    }

    /// Whether a rebuild has completed.
    pub fn is_loaded(&self) -> bool {
        self.loaded.load(Ordering::SeqCst)
    }

    /// Rebuilds every projection from the grant streams.
    ///
    /// A failed read is returned and leaves the snapshot unloaded, so the
    /// caller refusing startup is what fails closed.
    pub async fn rebuild(&self, store: &SqliteTicketStore, now: u64) -> Result<()> {
        let records = store.list_grant_records().await?;
        let mut denials = BTreeMap::new();
        let mut epochs = BTreeMap::new();
        let mut denied_grants = BTreeMap::new();
        for record in &records {
            let Some(key) = record.grant_key() else {
                continue;
            };
            if let Some(prune_at) = record.state.closed_prune_at {
                if prune_at > now {
                    denials.insert(DenyKey::Grant(key), prune_at);
                    denied_grants.insert(
                        key,
                        (record.state.node_id.clone(), record.state.share_id.clone()),
                    );
                }
                continue;
            }
            if record.state.is_known() {
                epochs.insert(key, record.state.epoch);
            }
        }
        *self.denials.write().unwrap_or_else(|e| e.into_inner()) = denials;
        *self.epochs.write().unwrap_or_else(|e| e.into_inner()) = epochs;
        *self
            .denied_grants
            .write()
            .unwrap_or_else(|e| e.into_inner()) = denied_grants;
        self.loaded.store(true, Ordering::SeqCst);
        Ok(())
    }

    /// Records one closed grant, dropping its epoch row.
    pub fn close_grant(&self, key: [u8; 16], node_id: &str, share_id: &str, prune_at: u64) {
        self.epochs
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key);
        self.denials
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(DenyKey::Grant(key), prune_at);
        self.denied_grants
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, (node_id.to_owned(), share_id.to_owned()));
    }

    /// Registers a live grant's current epoch.
    pub fn open_grant(&self, key: [u8; 16], epoch: u64) {
        self.epochs
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, epoch);
    }

    /// Drops every entry whose prune time has passed.
    ///
    /// A pruned grant keeps no epoch row either, so a window presented after
    /// its grant entry is pruned is refused as an unknown grant rather than
    /// admitted.
    pub fn prune_expired(&self, now: u64) {
        let mut denials = self.denials.write().unwrap_or_else(|e| e.into_inner());
        denials.retain(|_, prune_at| *prune_at > now);
        let live: BTreeSet<[u8; 16]> = denials
            .keys()
            .filter_map(|key| match key {
                DenyKey::Grant(id) => Some(*id),
                _ => None,
            })
            .collect();
        drop(denials);
        self.denied_grants
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|key, _| live.contains(key));
    }

    /// The Spaces `node_id` is denied on, from the by-node projection.
    pub fn denied_spaces(&self, node_id: &str) -> BTreeSet<String> {
        let denials = self.denials.read().unwrap_or_else(|e| e.into_inner());
        self.denied_grants
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(key, (node, _))| {
                node == node_id && denials.contains_key(&DenyKey::Grant(**key))
            })
            .map(|(_, (_, share_id))| share_id.clone())
            .collect()
    }

    /// The grant's current epoch, or `None` when it is not a live grant here.
    pub fn grant_epoch(&self, key: &[u8; 16]) -> Option<u64> {
        self.epochs
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .copied()
    }

    /// The deny entries this snapshot holds, for diagnostics and tests.
    pub fn entries(&self) -> Vec<(DenyKey, u64)> {
        self.denials
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(key, prune_at)| (*key, *prune_at))
            .collect()
    }

    /// A retired owner device, covering everything it signed.
    pub fn deny_device(&self, device: EndpointId) {
        self.denials
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(DenyKey::Device(device), u64::MAX);
    }

    /// A single revoked window.
    pub fn deny_capability(&self, capability_id: [u8; 16], prune_at: u64) {
        self.denials
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(DenyKey::Capability(capability_id), prune_at);
    }
}

impl DenyView for DenySnapshot {
    fn is_denied(&self, entry: DenyKey) -> bool {
        if !self.is_loaded() {
            return true;
        }
        self.denials
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(&entry)
    }

    fn current_epoch(&self, grant_id: [u8; 16]) -> Option<u64> {
        if !self.is_loaded() {
            return None;
        }
        self.grant_epoch(&grant_id)
    }
}
