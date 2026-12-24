//! On-disk key store for owned v2 Spaces.
//!
//! One file per Space under `<data_dir>/keys/`, mode 0600: the Space key `K`,
//! the Space secret and every epoch key. Secret bytes live only here — the
//! event log carries epoch numbers, never key material. Purging a Space
//! overwrites the file and removes it (crypto-shredding).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, anyhow};
use iroh::SecretKey;
use kinhive_protocol::SymKey;
use serde::{Deserialize, Serialize};

/// The directory inside the data dir holding v2 Space key files.
const KEY_DIR: &str = "keys";

/// One Space's key material as stored.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredSpaceKeys {
    space_id: String,
    k_secret: String,
    space_secret: String,
    epoch: u64,
    epoch_keys: BTreeMap<u64, String>,
}

/// The decrypted key material of one owned v2 Space.
#[derive(Debug, Clone)]
pub struct SpaceKeys {
    pub space_id: String,
    pub k_secret: SecretKey,
    pub space_secret: SymKey,
    pub epoch: u64,
    pub epoch_keys: BTreeMap<u64, SymKey>,
}

impl SpaceKeys {
    /// The current epoch key.
    pub fn current_epoch_key(&self) -> Option<SymKey> {
        self.epoch_keys.get(&self.epoch).copied()
    }
}

/// The per-node key store.
#[derive(Debug)]
pub struct KeyStore {
    root: PathBuf,
    lock: Mutex<()>,
}

fn decode_key(hex_str: &str) -> Result<SymKey> {
    let bytes = hex::decode(hex_str).context("decode key hex")?;
    let key: SymKey = bytes
        .try_into()
        .map_err(|_| anyhow!("stored key has wrong length"))?;
    Ok(key)
}

fn encode_key(key: &SymKey) -> String {
    hex::encode(key)
}

impl KeyStore {
    /// Opens the store rooted at `<data_dir>/keys`.
    pub fn new(data_dir: &Path) -> Self {
        Self {
            root: data_dir.join(KEY_DIR),
            lock: Mutex::new(()),
        }
    }

    /// The directory this store writes into.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The key file of `space_id`.
    pub(crate) fn path_for(&self, space_id: &str) -> PathBuf {
        self.root.join(format!("{space_id}.json"))
    }

    fn read(&self, space_id: &str) -> Result<Option<SpaceKeys>> {
        let path = self.path_for(space_id);
        let raw = match std::fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => {
                return Err(err).with_context(|| format!("read key file {}", path.display()));
            }
        };
        let stored: StoredSpaceKeys = serde_json::from_str(&raw)
            .with_context(|| format!("parse key file {}", path.display()))?;
        let k_bytes = decode_key(&stored.k_secret)?;
        let space_secret = decode_key(&stored.space_secret)?;
        let mut epoch_keys = BTreeMap::new();
        for (epoch, key) in &stored.epoch_keys {
            epoch_keys.insert(*epoch, decode_key(key)?);
        }
        Ok(Some(SpaceKeys {
            space_id: stored.space_id,
            k_secret: SecretKey::from_bytes(&k_bytes),
            space_secret,
            epoch: stored.epoch,
            epoch_keys,
        }))
    }

    fn write(&self, keys: &SpaceKeys) -> Result<()> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;

        std::fs::create_dir_all(&self.root)?;
        let stored = StoredSpaceKeys {
            space_id: keys.space_id.clone(),
            k_secret: encode_key(&keys.k_secret.to_bytes()),
            space_secret: encode_key(&keys.space_secret),
            epoch: keys.epoch,
            epoch_keys: keys
                .epoch_keys
                .iter()
                .map(|(epoch, key)| (*epoch, encode_key(key)))
                .collect(),
        };
        let path = self.path_for(&keys.space_id);
        let tmp = path.with_extension("json.tmp");
        let _guard = self.lock.lock().unwrap_or_else(|err| err.into_inner());
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(serde_json::to_string(&stored)?.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    /// Stores the key material of a newly created owned v2 Space.
    pub fn create_space(
        &self,
        space_id: &str,
        k_secret: SecretKey,
        space_secret: SymKey,
        epoch_key: SymKey,
    ) -> Result<()> {
        let mut epoch_keys = BTreeMap::new();
        epoch_keys.insert(0, epoch_key);
        self.write(&SpaceKeys {
            space_id: space_id.to_owned(),
            k_secret,
            space_secret,
            epoch: 0,
            epoch_keys,
        })
    }

    /// Loads a Space's key material, when this node holds it.
    pub fn load_space(&self, space_id: &str) -> Result<Option<SpaceKeys>> {
        self.read(space_id)
    }

    /// Whether this node holds `K` for `space_id`.
    pub fn has_space_key(&self, space_id: &str) -> bool {
        self.path_for(space_id).exists()
    }

    /// Whether this node holds `K` for any Space.
    pub fn any_space(&self) -> bool {
        std::fs::read_dir(&self.root)
            .map(|entries| {
                entries.flatten().any(|entry| {
                    entry
                        .path()
                        .extension()
                        .is_some_and(|extension| extension == "json")
                })
            })
            .unwrap_or(false)
    }

    /// Adds a new epoch key and makes it current.
    pub fn put_epoch_key(&self, space_id: &str, epoch: u64, key: SymKey) -> Result<()> {
        let mut keys = self
            .read(space_id)?
            .ok_or_else(|| anyhow!("space {space_id} has no key material"))?;
        keys.epoch_keys.insert(epoch, key);
        keys.epoch = epoch;
        self.write(&keys)
    }

    /// Adds a new epoch key without moving the current-epoch pointer: the
    /// newest signed head names the epoch that is current.
    pub fn stage_epoch_key(&self, space_id: &str, epoch: u64, key: SymKey) -> Result<()> {
        let mut keys = self
            .read(space_id)?
            .ok_or_else(|| anyhow!("space {space_id} has no key material"))?;
        keys.epoch_keys.insert(epoch, key);
        self.write(&keys)
    }

    /// The current epoch number and key.
    pub fn current_epoch(&self, space_id: &str) -> Result<Option<(u64, SymKey)>> {
        let Some(keys) = self.read(space_id)? else {
            return Ok(None);
        };
        Ok(keys.current_epoch_key().map(|key| (keys.epoch, key)))
    }

    /// One epoch key by number.
    pub fn epoch_key(&self, space_id: &str, epoch: u64) -> Result<Option<SymKey>> {
        Ok(self
            .read(space_id)?
            .and_then(|keys| keys.epoch_keys.get(&epoch).copied()))
    }

    /// Drops an epoch key after compaction removed the last page set using it.
    pub fn remove_epoch_key(&self, space_id: &str, epoch: u64) -> Result<()> {
        let Some(mut keys) = self.read(space_id)? else {
            return Ok(());
        };
        if keys.epoch_keys.remove(&epoch).is_some() {
            self.write(&keys)?;
        }
        Ok(())
    }

    /// Destroys every key of a Space: overwrite the file and remove it.
    pub fn purge(&self, space_id: &str) -> Result<()> {
        let path = self.path_for(space_id);
        if !path.exists() {
            return Ok(());
        }
        if let Ok(raw) = std::fs::read(&path) {
            let zeros = vec![0u8; raw.len()];
            let _ = std::fs::write(&path, zeros);
        }
        std::fs::remove_file(&path).with_context(|| format!("remove key file {}", path.display()))
    }
}
