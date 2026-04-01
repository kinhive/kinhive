use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::Result;
use iroh_docs::NamespaceId;
use tokio::{
    sync::Mutex,
    task::JoinHandle,
    time::{interval, MissedTickBehavior},
};

#[derive(Debug, Clone)]
pub struct SyncProgress {
    pub share_id: String,
    pub phase: String,
    pub processed_items: u64,
    pub total_items: Option<u64>,
    pub updated_at: std::time::SystemTime,
    pub message: String,
    pub is_error: bool,
}

#[derive(Debug)]
pub struct ReadSyncManager {
    tasks: Arc<Mutex<HashMap<NamespaceId, JoinHandle<()>>>>,
    progress: Arc<Mutex<HashMap<String, SyncProgress>>>,
}

impl ReadSyncManager {
    pub fn new() -> Self {
        Self {
            tasks: Arc::new(Mutex::new(HashMap::new())),
            progress: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn set_progress(
        &self,
        share_id: &str,
        phase: &str,
        processed_items: u64,
        total_items: Option<u64>,
        message: String,
    ) {
        let mut progress = self.progress.lock().await;
        progress.insert(
            share_id.to_string(),
            SyncProgress {
                share_id: share_id.to_string(),
                phase: phase.to_string(),
                processed_items,
                total_items,
                updated_at: std::time::SystemTime::now(),
                message,
                is_error: false,
            },
        );
    }

    pub async fn set_error(&self, share_id: &str, message: String) {
        let mut progress = self.progress.lock().await;
        progress.insert(
            share_id.to_string(),
            SyncProgress {
                share_id: share_id.to_string(),
                phase: "error".to_string(),
                processed_items: 0,
                total_items: None,
                updated_at: std::time::SystemTime::now(),
                message,
                is_error: true,
            },
        );
    }

    pub async fn get_progress(&self, share_id: &str) -> Option<SyncProgress> {
        self.progress.lock().await.get(share_id).cloned()
    }

    pub async fn start_or_replace(
        &self,
        doc_id: NamespaceId,
        task: impl std::future::Future<Output = ()> + Send + 'static,
    ) {
        let mut tasks = self.tasks.lock().await;
        if let Some(handle) = tasks.remove(&doc_id) {
            handle.abort();
        }
        tasks.insert(doc_id, tokio::spawn(task));
    }

    pub async fn stop_all(&self) {
        let mut tasks = self.tasks.lock().await;
        for (_, task) in tasks.drain() {
            task.abort();
        }
    }

    pub fn progress_throttle() -> ProgressThrottle {
        ProgressThrottle::new(Duration::from_millis(750))
    }

    pub fn sync_interval() -> tokio::time::Interval {
        let mut ticker = interval(Duration::from_secs(3));
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        ticker
    }
}

pub struct ProgressThrottle {
    min_interval: Duration,
    last_emit: Instant,
}

impl ProgressThrottle {
    pub fn new(min_interval: Duration) -> Self {
        Self {
            min_interval,
            last_emit: Instant::now() - min_interval,
        }
    }

    pub fn should_emit(&mut self) -> bool {
        if self.last_emit.elapsed() >= self.min_interval {
            self.last_emit = Instant::now();
            true
        } else {
            false
        }
    }
}

pub fn parse_root_path(path: &str) -> Result<PathBuf> {
    Ok(PathBuf::from(path))
}
