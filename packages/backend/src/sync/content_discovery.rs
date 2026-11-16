//! Registry-backed provider discovery for the share-path content fetcher.
//!
//! [`RegistryDiscovery`] answers iroh-blobs' `Downloader` with the providers
//! the [`ContentProviderRegistry`] knows for one space, keeping only peers
//! that granted us `can_sync_from` for that space. A provider without such a
//! grant is never offered, so the downloader cannot contact it.

use std::sync::Arc;

use futures::StreamExt;
use futures::stream::BoxStream;
use iroh::EndpointId;
use iroh_blobs::HashAndFormat;
use iroh_blobs::api::downloader::ContentDiscovery;
use tracing::{debug, warn};

use crate::AppState;
use crate::store::content_provider_registry::ContentProviderRegistry;
use crate::ticket_store::SqliteTicketStore;

/// Trusted providers of a blob within one space.
#[derive(Clone)]
pub struct RegistryDiscovery {
    content_providers: ContentProviderRegistry,
    ticket_store: Arc<SqliteTicketStore>,
    our_node_id: String,
    space_id: String,
}

impl std::fmt::Debug for RegistryDiscovery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegistryDiscovery")
            .field("space_id", &self.space_id)
            .finish()
    }
}

impl RegistryDiscovery {
    pub fn new(state: &AppState, space_id: &str) -> Self {
        Self {
            content_providers: state.content_providers.clone(),
            ticket_store: state.ticket_store.clone(),
            our_node_id: state.our_node_id.clone(),
            space_id: space_id.to_owned(),
        }
    }

    /// Registered providers of `hash` that granted us `can_sync_from`.
    pub async fn trusted_providers(&self, hash: &str) -> Vec<EndpointId> {
        let mut trusted = Vec::new();
        for provider_id in self
            .content_providers
            .providers_for(&self.space_id, hash)
            .await
        {
            if !self.grants_sync_from(&provider_id).await {
                continue;
            }
            match provider_id.parse::<EndpointId>() {
                Ok(id) => trusted.push(id),
                Err(e) => warn!(provider = %provider_id, error = %e, "invalid provider id"),
            }
        }
        trusted
    }

    /// Every peer that granted us `can_sync_from` for this space, whether or
    /// not it is registered for a particular hash.
    ///
    /// This is the first-fetch fallback: a peer holds the manifest of a Space
    /// without necessarily holding every blob in it, so a hash no provider has
    /// served yet is offered to every trusted peer once. The demotion set then
    /// narrows the set for that hash.
    pub async fn trusted_providers_for_space(&self) -> Vec<EndpointId> {
        let rows = match self.ticket_store.list_all_trust_state_cache_rows().await {
            Ok(rows) => rows,
            Err(e) => {
                warn!(space = %self.space_id, error = %e, "trust cache unreadable — no providers offered");
                return Vec::new();
            }
        };
        let suffix = format!(":{}", self.our_node_id);
        let mut trusted = Vec::new();
        for row in rows {
            let Some(granter) = row.stream_id.strip_prefix("trust:") else {
                continue;
            };
            let Some(granter) = granter.strip_suffix(&suffix) else {
                continue;
            };
            let granted = row
                .state
                .grants
                .get(&self.space_id)
                .is_some_and(|grant| grant.capabilities.can_sync_from);
            if !granted {
                continue;
            }
            match granter.parse::<EndpointId>() {
                Ok(id) if id.to_string() != self.our_node_id => trusted.push(id),
                Ok(_) => {}
                Err(e) => warn!(provider = %granter, error = %e, "invalid provider id"),
            }
        }
        trusted
    }

    async fn grants_sync_from(&self, provider_id: &str) -> bool {
        let stream_id = format!("trust:{provider_id}:{}", self.our_node_id);
        match self.ticket_store.load_trust_state_cache(&stream_id).await {
            Ok(Some(row)) => {
                let granted = row
                    .state
                    .grants
                    .get(&self.space_id)
                    .is_some_and(|grant| grant.capabilities.can_sync_from);
                if !granted {
                    debug!(provider = %provider_id, space = %self.space_id, "provider lacks can_sync_from");
                }
                granted
            }
            Ok(None) => false,
            Err(e) => {
                warn!(provider = %provider_id, error = %e, "trust state unreadable — skipping provider");
                false
            }
        }
    }
}

impl ContentDiscovery for RegistryDiscovery {
    fn find_providers(&self, hash: HashAndFormat) -> BoxStream<'static, EndpointId> {
        let discovery = self.clone();
        let (tx, rx) = tokio::sync::mpsc::channel(16);
        tokio::spawn(async move {
            for id in discovery.trusted_providers(&hash.hash.to_string()).await {
                if tx.send(id).await.is_err() {
                    break;
                }
            }
        });
        futures::stream::unfold(
            rx,
            |mut rx| async move { rx.recv().await.map(|id| (id, rx)) },
        )
        .boxed()
    }
}
