use std::{collections::HashSet, path::PathBuf};

use iroh::EndpointId;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

#[derive(Default, Serialize, Deserialize)]
struct TrustedPeersFile {
    peers: Vec<String>,
}

/// Stores peer IDs discovered from accepted tickets so strict-mode restarts
/// can restore the whitelist quickly.
#[derive(Debug)]
pub struct TrustedPeersStore {
    path: PathBuf,
    peers: Mutex<HashSet<String>>,
}

impl TrustedPeersStore {
    pub async fn load(path: PathBuf) -> anyhow::Result<Self> {
        let peers = if tokio::fs::try_exists(&path).await? {
            let bytes = tokio::fs::read(&path).await?;
            let file: TrustedPeersFile = serde_json::from_slice(&bytes)?;
            file.peers.into_iter().collect()
        } else {
            HashSet::new()
        };

        Ok(Self {
            path,
            peers: Mutex::new(peers),
        })
    }

    pub async fn ids(&self) -> Vec<String> {
        let peers = self.peers.lock().await;
        peers.iter().cloned().collect()
    }

    pub async fn remember_many<I>(&self, ids: I) -> anyhow::Result<usize>
    where
        I: IntoIterator<Item = EndpointId>,
    {
        let mut peers = self.peers.lock().await;
        let mut changed = 0usize;

        for id in ids {
            if peers.insert(id.to_string()) {
                changed += 1;
            }
        }

        if changed > 0 {
            self.persist_locked(&peers).await?;
        }

        Ok(changed)
    }

    pub async fn remove(&self, id: EndpointId) -> anyhow::Result<bool> {
        let mut peers = self.peers.lock().await;
        let removed = peers.remove(&id.to_string());
        if removed {
            self.persist_locked(&peers).await?;
        }
        Ok(removed)
    }

    async fn persist_locked(&self, peers: &HashSet<String>) -> anyhow::Result<()> {
        let mut values: Vec<String> = peers.iter().cloned().collect();
        values.sort_unstable();
        let payload = serde_json::to_vec_pretty(&TrustedPeersFile { peers: values })?;

        if let Some(parent) = self.path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        tokio::fs::write(&self.path, payload).await?;
        Ok(())
    }
}
