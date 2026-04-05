use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use anyhow::Result;
use bytes::Bytes;
use iroh_docs::{NamespaceId, api::DocsApi};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tokio::time::{Duration, interval};

struct FileState {
    size: u64,
    mtime: SystemTime,
}

fn normalize_relative_path(full_path: &Path, root_path: &Path) -> Option<String> {
    let rel = full_path.strip_prefix(root_path).ok()?;
    let rel = rel.to_string_lossy().replace('\\', "/");
    if rel.is_empty() {
        return None;
    }
    Some(rel)
}

/// Manages per-doc filesystem watchers.
///
/// Spawns one background polling task per document to detect filesystem changes
/// and sync them into the Iroh document store.
///
/// **Current approach**: Polls with `walkdir::WalkDir` every 2 seconds.
/// **Future**: Replace with OS-native watching (inotify, FSEvents, etc.) via `notify` crate.
#[derive(Clone)]
pub struct WatcherManager {
    docs: Arc<DocsApi>,
    watchers: Arc<Mutex<HashMap<NamespaceId, JoinHandle<()>>>>,
}

impl WatcherManager {
    pub fn new(docs: Arc<DocsApi>) -> Self {
        Self {
            docs,
            watchers: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Start a background polling watcher for `doc_id` at `root_path`.
    /// No-ops if a watcher for `doc_id` is already running.
    pub async fn start_watcher(&self, doc_id: NamespaceId, root_path: PathBuf) -> Result<()> {
        let mut watchers = self.watchers.lock().await;
        if watchers.contains_key(&doc_id) {
            return Ok(());
        }

        tokio::fs::create_dir_all(&root_path).await?;

        let docs = self.docs.clone();
        let handle = tokio::spawn(async move {
            let mut file_states: HashMap<String, FileState> = HashMap::new();
            let mut ticker = interval(Duration::from_secs(2));
            loop {
                ticker.tick().await;
                if let Err(e) = scan(&docs, doc_id, &root_path, &mut file_states).await {
                    eprintln!("[WatcherManager] Scan error for {}: {}", doc_id, e);
                }
            }
        });

        watchers.insert(doc_id, handle);
        println!("[WatcherManager] Started watcher for {}", doc_id);
        Ok(())
    }

    /// Abort the watcher for `doc_id`.
    pub async fn stop_watcher(&self, doc_id: &NamespaceId) {
        let mut watchers = self.watchers.lock().await;
        if let Some(handle) = watchers.remove(doc_id) {
            handle.abort();
            println!("[WatcherManager] Stopped watcher for {}", doc_id);
        }
    }

    /// Abort all active watchers.
    pub async fn stop_all(&self) {
        let mut watchers = self.watchers.lock().await;
        for (id, handle) in watchers.drain() {
            handle.abort();
            println!("[WatcherManager] Stopped watcher for {}", id);
        }
    }

    pub async fn active_watcher_count(&self) -> usize {
        self.watchers.lock().await.len()
    }
}

/// Scan `root_path` and sync changes into the Iroh doc.
async fn scan(
    docs: &DocsApi,
    doc_id: NamespaceId,
    root_path: &Path,
    file_states: &mut HashMap<String, FileState>,
) -> Result<()> {
    let doc = match docs.open(doc_id).await? {
        Some(doc) => doc,
        None => return Err(anyhow::anyhow!("Doc {} not found", doc_id)),
    };
    let author = docs.author_default().await?;
    let mut current_files: HashSet<String> = HashSet::new();

    // Recursively walk the directory via walkdir (synchronous iterator; fine for 2-second polling).
    for entry in walkdir::WalkDir::new(root_path)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }

        let full_path = entry.path();
        let Some(rel_path) = normalize_relative_path(full_path, root_path) else {
            continue;
        };

        current_files.insert(rel_path.clone());

        let meta = match tokio::fs::metadata(full_path).await {
            Ok(m) => m,
            Err(_) => continue,
        };
        let size = meta.len();
        let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);

        let needs_sync = match file_states.get(&rel_path) {
            Some(state) => state.size != size || state.mtime != mtime,
            None => true,
        };

        if needs_sync {
            // iroh-docs rejects empty values as entries; skip until file has content.
            if size == 0 {
                continue;
            }

            let content = tokio::fs::read(full_path).await?;

            // Store file content blob
            let file_key = format!("file:{}", rel_path);
            if let Err(err) = doc
                .set_bytes(
                    author,
                    Bytes::from(file_key.into_bytes()),
                    Bytes::from(content),
                )
                .await
            {
                eprintln!(
                    "[WatcherManager] Failed to set content for {}: {}",
                    rel_path, err
                );
                continue;
            }

            // Store JSON metadata alongside
            let meta_key = format!("meta:file:{}", rel_path);
            let mtime_ms = mtime
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            let metadata = serde_json::json!({ "size": size, "mtimeMs": mtime_ms }).to_string();
            if let Err(err) = doc
                .set_bytes(
                    author,
                    Bytes::from(meta_key.into_bytes()),
                    Bytes::from(metadata.into_bytes()),
                )
                .await
            {
                eprintln!(
                    "[WatcherManager] Failed to set metadata for {}: {}",
                    rel_path, err
                );
                continue;
            }

            file_states.insert(rel_path, FileState { size, mtime });
        }
    }

    // Remove entries for files that no longer exist locally
    let removed: Vec<String> = file_states
        .keys()
        .filter(|k| !current_files.contains(*k))
        .cloned()
        .collect();

    for rel_path in removed {
        let file_key = format!("file:{}", rel_path);
        let meta_key = format!("meta:file:{}", rel_path);
        if let Err(err) = doc.del(author, Bytes::from(file_key.into_bytes())).await {
            eprintln!(
                "[WatcherManager] Failed to delete content key for {}: {}",
                rel_path, err
            );
        }
        if let Err(err) = doc.del(author, Bytes::from(meta_key.into_bytes())).await {
            eprintln!(
                "[WatcherManager] Failed to delete metadata key for {}: {}",
                rel_path, err
            );
        }
        file_states.remove(&rel_path);
        println!("[WatcherManager] Removed file from doc: {}", rel_path);
    }

    Ok(())
}
