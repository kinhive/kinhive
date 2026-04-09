use std::path::Path;

use bytes::Bytes;

use crate::{mirror_state::PathKind, reconciler::ReconciliationAction};

#[derive(Debug, Clone)]
pub struct FsApplyWork {
    pub action: ReconciliationAction,
    pub bytes: Option<Bytes>,
}

#[derive(Debug)]
pub struct FsApplyResult {
    pub relative_path: String,
    pub kind: FsApplyResultKind,
}

#[derive(Debug)]
pub enum FsApplyResultKind {
    Success {
        path_kind: PathKind,
        content_hash: Option<String>,
        last_seen_revision: Option<String>,
    },
    DeleteSuccess,
    Error {
        message: String,
    },
}

impl FsApplyResultKind {
    pub fn into_success_parts(self) -> Option<(PathKind, Option<String>, Option<String>)> {
        match self {
            Self::Success {
                path_kind,
                content_hash,
                last_seen_revision,
            } => Some((path_kind, content_hash, last_seen_revision)),
            _ => None,
        }
    }
}

pub trait FileSystem {
    fn create_dir_all(&self, path: &Path) -> std::io::Result<()>;
    fn write(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()>;
    fn remove_file(&self, path: &Path) -> std::io::Result<()>;
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()>;
}

pub struct StdFileSystem;

impl FileSystem for StdFileSystem {
    fn create_dir_all(&self, path: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(path)
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::write(path, bytes)
    }

    fn remove_file(&self, path: &Path) -> std::io::Result<()> {
        std::fs::remove_file(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::rename(from, to)
    }
}

pub fn apply_batch(root_path: &Path, apply_batch: Vec<FsApplyWork>) -> Vec<FsApplyResult> {
    let fs = StdFileSystem;
    apply_batch_with_fs(&fs, root_path, apply_batch)
}

/// Apply a reconciliation batch to `root_path`.
///
/// Each action is applied to the real filesystem via `fs`:
///
/// - **Create / Update**: `create_dir_all` is called on the parent directory
///   before writing, so deeply-nested paths are always reachable.
/// - **Rename**: `create_dir_all` is called on the destination parent.  If the
///   OS rename fails (cross-device or missing source), the action falls back to
///   a write + delete.
/// - **Delete**: a `NotFound` result is treated as success (idempotent).
///
/// Results are returned in the same order as the input, one per action.
pub fn apply_batch_with_fs<F: FileSystem>(
    fs: &F,
    root_path: &Path,
    apply_batch: Vec<FsApplyWork>,
) -> Vec<FsApplyResult> {
    let mut results = Vec::new();
    for work in apply_batch {
        match work.action {
            ReconciliationAction::Create {
                relative_path,
                content_hash,
                last_seen_revision,
            } => {
                let full_path = root_path.join(&relative_path);
                if let Some(parent) = full_path.parent() {
                    let _ = fs.create_dir_all(parent);
                }
                match fs.write(&full_path, &work.bytes.unwrap_or_default()) {
                    Ok(()) => {
                        results.push(FsApplyResult {
                            relative_path,
                            kind: FsApplyResultKind::Success {
                                path_kind: PathKind::Mirrored,
                                content_hash: Some(content_hash),
                                last_seen_revision: Some(last_seen_revision),
                            },
                        });
                    }
                    Err(err) => {
                        results.push(FsApplyResult {
                            relative_path,
                            kind: FsApplyResultKind::Error {
                                message: format!("write failed: {}", err),
                            },
                        });
                    }
                }
            }
            ReconciliationAction::Update {
                relative_path,
                new_content_hash: content_hash,
                last_seen_revision,
                ..
            } => {
                let full_path = root_path.join(&relative_path);
                if let Some(parent) = full_path.parent() {
                    let _ = fs.create_dir_all(parent);
                }
                match fs.write(&full_path, &work.bytes.unwrap_or_default()) {
                    Ok(()) => {
                        results.push(FsApplyResult {
                            relative_path,
                            kind: FsApplyResultKind::Success {
                                path_kind: PathKind::Mirrored,
                                content_hash: Some(content_hash),
                                last_seen_revision: Some(last_seen_revision),
                            },
                        });
                    }
                    Err(err) => {
                        results.push(FsApplyResult {
                            relative_path,
                            kind: FsApplyResultKind::Error {
                                message: format!("write failed: {}", err),
                            },
                        });
                    }
                }
            }
            ReconciliationAction::Delete { relative_path } => {
                let full_path = root_path.join(&relative_path);
                match fs.remove_file(&full_path) {
                    Ok(()) => {
                        results.push(FsApplyResult {
                            relative_path,
                            kind: FsApplyResultKind::DeleteSuccess,
                        });
                    }
                    Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                        results.push(FsApplyResult {
                            relative_path,
                            kind: FsApplyResultKind::Error {
                                message: format!("delete failed: {}", err),
                            },
                        });
                    }
                    Err(_) => {
                        results.push(FsApplyResult {
                            relative_path,
                            kind: FsApplyResultKind::DeleteSuccess,
                        });
                    }
                }
            }
            ReconciliationAction::Rename {
                from_path,
                to_path,
                content_hash,
                last_seen_revision,
            } => {
                let from_full = root_path.join(&from_path);
                let to_full = root_path.join(&to_path);
                if let Some(parent) = to_full.parent() {
                    let _ = fs.create_dir_all(parent);
                }
                if fs.rename(&from_full, &to_full).is_ok() {
                    results.push(FsApplyResult {
                        relative_path: to_path,
                        kind: FsApplyResultKind::Success {
                            path_kind: PathKind::Mirrored,
                            content_hash: Some(content_hash),
                            last_seen_revision: Some(last_seen_revision),
                        },
                    });
                } else if fs.write(&to_full, &work.bytes.unwrap_or_default()).is_ok() {
                    let _ = fs.remove_file(&from_full);
                    results.push(FsApplyResult {
                        relative_path: to_path,
                        kind: FsApplyResultKind::Success {
                            path_kind: PathKind::Mirrored,
                            content_hash: Some(content_hash),
                            last_seen_revision: Some(last_seen_revision),
                        },
                    });
                } else {
                    results.push(FsApplyResult {
                        relative_path: to_path,
                        kind: FsApplyResultKind::Error {
                            message: "rename failed and fallback write also failed".to_string(),
                        },
                    });
                }
            }
        }
    }

    results
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use tempfile::TempDir;

    use super::{FsApplyResultKind, FsApplyWork, apply_batch};
    use crate::reconciler::ReconciliationAction;

    #[test]
    fn delete_not_found_is_treated_as_success() {
        let temp = TempDir::new().expect("temp dir");
        let root = temp.path();
        let batch = vec![FsApplyWork {
            action: ReconciliationAction::Delete {
                relative_path: "missing.txt".to_string(),
            },
            bytes: None,
        }];

        let out = apply_batch(root, batch);
        assert!(matches!(out[0].kind, FsApplyResultKind::DeleteSuccess));
    }

    #[test]
    fn rename_falls_back_to_write_plus_delete_when_rename_fails() {
        let temp = TempDir::new().expect("temp dir");
        let root = temp.path();
        let old_parent = root.join("old");
        std::fs::create_dir_all(&old_parent).expect("create old parent");
        std::fs::write(old_parent.join("name.txt"), b"old-bytes").expect("seed old file");

        let batch = vec![FsApplyWork {
            action: ReconciliationAction::Rename {
                // Force rename failure by targeting a missing source path,
                // then validate fallback write succeeds.
                from_path: "old/missing.txt".to_string(),
                to_path: "new/name.txt".to_string(),
                content_hash: "hash".to_string(),
                last_seen_revision: "rev".to_string(),
            },
            bytes: Some(Bytes::from_static(b"new-bytes")),
        }];

        let out = apply_batch(root, batch);
        assert!(matches!(out[0].kind, FsApplyResultKind::Success { .. }));
        assert!(root.join("new/name.txt").exists());
        assert!(root.join("old/name.txt").exists());
    }

    #[test]
    fn write_failure_returns_error_result() {
        let temp = TempDir::new().expect("temp dir");
        let root = temp.path();
        std::fs::create_dir_all(root.join("file.txt")).expect("create dir to force write failure");

        let batch = vec![FsApplyWork {
            action: ReconciliationAction::Create {
                relative_path: "file.txt".to_string(),
                content_hash: "hash".to_string(),
                last_seen_revision: "rev".to_string(),
            },
            bytes: Some(Bytes::from_static(b"content")),
        }];

        let out = apply_batch(root, batch);
        assert!(matches!(out[0].kind, FsApplyResultKind::Error { .. }));
    }
}
