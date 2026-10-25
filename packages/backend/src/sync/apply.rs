use std::path::{Path, PathBuf};

use bytes::Bytes;

use crate::sync::safe_path::{SafeRelativePath, SafeRoot};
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
/// Every action path is parsed through [`SafeRelativePath`] before it is joined
/// onto the root, and every filesystem access stays inside the root even when
/// symlinks are present. Unsafe paths produce an error result instead of
/// touching the filesystem.
///
/// Each action is applied to the real filesystem via `fs`:
///
/// - **Create / Update**: missing parent directories are created one level at a
///   time under the root before writing, so deeply-nested paths are always
///   reachable.
/// - **Rename**: the destination parents are created the same way.  If the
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
    let root = init_root(fs, root_path);
    let mut results = Vec::new();
    for work in apply_batch {
        let root = match &root {
            Ok(root) => root,
            Err(message) => {
                results.push(error_result(
                    action_target(&work.action).to_string(),
                    format!("mirror root unusable: {message}"),
                ));
                continue;
            }
        };
        match work.action {
            ReconciliationAction::Create {
                relative_path,
                content_hash,
                last_seen_revision,
            } => {
                let (relative_path, full_path) = match resolve_under_root(root, &relative_path) {
                    Ok(target) => target,
                    Err(message) => {
                        results.push(error_result(relative_path, message));
                        continue;
                    }
                };
                if let Err(err) = root.prepare_write_target(&full_path) {
                    results.push(error_result(relative_path, err.to_string()));
                    continue;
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
                        results.push(error_result(
                            relative_path,
                            format!("write failed: {}", err),
                        ));
                    }
                }
            }
            ReconciliationAction::Update {
                relative_path,
                new_content_hash: content_hash,
                last_seen_revision,
                ..
            } => {
                let (relative_path, full_path) = match resolve_under_root(root, &relative_path) {
                    Ok(target) => target,
                    Err(message) => {
                        results.push(error_result(relative_path, message));
                        continue;
                    }
                };
                if let Err(err) = root.prepare_write_target(&full_path) {
                    results.push(error_result(relative_path, err.to_string()));
                    continue;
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
                        results.push(error_result(
                            relative_path,
                            format!("write failed: {}", err),
                        ));
                    }
                }
            }
            ReconciliationAction::Delete { relative_path } => {
                let (relative_path, full_path) = match resolve_under_root(root, &relative_path) {
                    Ok(target) => target,
                    Err(message) => {
                        results.push(error_result(relative_path, message));
                        continue;
                    }
                };
                if let Err(err) = root.verify_parent(&full_path) {
                    results.push(error_result(relative_path, err.to_string()));
                    continue;
                }
                match fs.remove_file(&full_path) {
                    Ok(()) => {
                        results.push(FsApplyResult {
                            relative_path,
                            kind: FsApplyResultKind::DeleteSuccess,
                        });
                    }
                    Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                        results.push(error_result(
                            relative_path,
                            format!("delete failed: {}", err),
                        ));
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
                let (to_path, to_full) = match resolve_under_root(root, &to_path) {
                    Ok(target) => target,
                    Err(message) => {
                        results.push(error_result(to_path, message));
                        continue;
                    }
                };
                let from_full = match resolve_under_root(root, &from_path) {
                    Ok((_, full_path)) => full_path,
                    Err(message) => {
                        results.push(error_result(to_path, message));
                        continue;
                    }
                };
                if let Err(err) = root.verify_parent(&from_full) {
                    results.push(error_result(to_path, err.to_string()));
                    continue;
                }
                if let Err(err) = root.prepare_write_target(&to_full) {
                    results.push(error_result(to_path, err.to_string()));
                    continue;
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
                    results.push(error_result(
                        to_path,
                        "rename failed and fallback write also failed".to_string(),
                    ));
                }
            }
        }
    }
    results
}

fn error_result(relative_path: String, message: String) -> FsApplyResult {
    FsApplyResult {
        relative_path,
        kind: FsApplyResultKind::Error { message },
    }
}

fn action_target(action: &ReconciliationAction) -> &str {
    match action {
        ReconciliationAction::Create { relative_path, .. }
        | ReconciliationAction::Update { relative_path, .. }
        | ReconciliationAction::Delete { relative_path } => relative_path,
        ReconciliationAction::Rename { to_path, .. } => to_path,
    }
}

fn init_root<F: FileSystem>(fs: &F, root_path: &Path) -> Result<SafeRoot, String> {
    fs.create_dir_all(root_path)
        .map_err(|err| err.to_string())?;
    SafeRoot::new(root_path).map_err(|err| err.to_string())
}

fn resolve_under_root(root: &SafeRoot, raw: &str) -> Result<(String, PathBuf), String> {
    let relative_path = SafeRelativePath::parse(raw.as_bytes())
        .map_err(|err| format!("unsafe relative path: {err}"))?;
    let full_path = root
        .join(&relative_path)
        .map_err(|err| format!("unsafe relative path: {err}"))?;
    // Parsing is canonical-only, so `raw` is already the canonical wire form.
    Ok((raw.to_string(), full_path))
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

    #[test]
    fn absolute_path_action_is_rejected() {
        let temp = TempDir::new().expect("temp dir");
        let root = temp.path().join("root");
        let outside = temp.path().join("outside.txt");
        let batch = vec![FsApplyWork {
            action: ReconciliationAction::Create {
                relative_path: outside.to_string_lossy().to_string(),
                content_hash: "hash".to_string(),
                last_seen_revision: "rev".to_string(),
            },
            bytes: Some(Bytes::from_static(b"pwned")),
        }];

        let out = apply_batch(&root, batch);
        assert!(matches!(out[0].kind, FsApplyResultKind::Error { .. }));
        assert!(!outside.exists());
    }

    #[test]
    fn parent_dir_traversal_is_rejected() {
        let temp = TempDir::new().expect("temp dir");
        let root = temp.path().join("root");
        std::fs::create_dir_all(&root).expect("create root");
        let batch = vec![
            FsApplyWork {
                action: ReconciliationAction::Create {
                    relative_path: "../escape.txt".to_string(),
                    content_hash: "hash".to_string(),
                    last_seen_revision: "rev".to_string(),
                },
                bytes: Some(Bytes::from_static(b"pwned")),
            },
            FsApplyWork {
                action: ReconciliationAction::Create {
                    relative_path: "nested/../../escape2.txt".to_string(),
                    content_hash: "hash".to_string(),
                    last_seen_revision: "rev".to_string(),
                },
                bytes: Some(Bytes::from_static(b"pwned")),
            },
            FsApplyWork {
                action: ReconciliationAction::Create {
                    relative_path: "nul\0byte.txt".to_string(),
                    content_hash: "hash".to_string(),
                    last_seen_revision: "rev".to_string(),
                },
                bytes: Some(Bytes::from_static(b"pwned")),
            },
            FsApplyWork {
                action: ReconciliationAction::Delete {
                    relative_path: "../escape.txt".to_string(),
                },
                bytes: None,
            },
            FsApplyWork {
                action: ReconciliationAction::Rename {
                    from_path: "../escape.txt".to_string(),
                    to_path: "../escape3.txt".to_string(),
                    content_hash: "hash".to_string(),
                    last_seen_revision: "rev".to_string(),
                },
                bytes: Some(Bytes::from_static(b"pwned")),
            },
        ];

        let out = apply_batch(&root, batch);
        for result in &out {
            assert!(
                matches!(result.kind, FsApplyResultKind::Error { .. }),
                "path: {}",
                result.relative_path
            );
        }
        assert!(!temp.path().join("escape.txt").exists());
        assert!(!temp.path().join("escape2.txt").exists());
        assert!(!temp.path().join("escape3.txt").exists());
    }

    /// Non-canonical keys are rejected, never normalized, and the local file
    /// tree is untouched.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-001)
    #[test]
    fn non_canonical_paths_are_rejected_without_touching_the_filesystem() {
        let temp = TempDir::new().expect("temp dir");
        let root = temp.path().join("root");
        let batch = vec![
            FsApplyWork {
                action: ReconciliationAction::Create {
                    relative_path: "a/./b//c.txt".to_string(),
                    content_hash: "hash".to_string(),
                    last_seen_revision: "rev".to_string(),
                },
                bytes: Some(Bytes::from_static(b"content")),
            },
            FsApplyWork {
                action: ReconciliationAction::Create {
                    relative_path: "./a/b".to_string(),
                    content_hash: "hash".to_string(),
                    last_seen_revision: "rev".to_string(),
                },
                bytes: Some(Bytes::from_static(b"content")),
            },
            FsApplyWork {
                action: ReconciliationAction::Create {
                    relative_path: "a/b/".to_string(),
                    content_hash: "hash".to_string(),
                    last_seen_revision: "rev".to_string(),
                },
                bytes: Some(Bytes::from_static(b"content")),
            },
        ];

        let out = apply_batch(&root, batch);
        for result in &out {
            assert!(
                matches!(result.kind, FsApplyResultKind::Error { .. }),
                "path: {}",
                result.relative_path
            );
        }
        assert!(!root.join("a").exists());
    }

    /// Names that some OS legitimately allows materialize byte for byte; in
    /// particular `a\b` and `a/b` are different names and never overwrite each
    /// other.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-002)
    #[cfg(unix)]
    #[test]
    fn awkward_but_legal_names_materialize_verbatim() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let temp = TempDir::new().expect("temp dir");
        let root = temp.path().join("root");
        let names: [&[u8]; 5] = [b"meeting 10:30.txt", b"a\\b", b"a:b", b"a.", b"CON.txt"];
        let batch: Vec<FsApplyWork> = names
            .iter()
            .map(|name| {
                let relative = String::from_utf8(name.to_vec()).expect("utf-8 name");
                FsApplyWork {
                    action: ReconciliationAction::Create {
                        relative_path: relative,
                        content_hash: "hash".to_string(),
                        last_seen_revision: "rev".to_string(),
                    },
                    bytes: Some(Bytes::from_static(b"content")),
                }
            })
            .chain(std::iter::once(FsApplyWork {
                action: ReconciliationAction::Create {
                    relative_path: "a/b".to_string(),
                    content_hash: "hash".to_string(),
                    last_seen_revision: "rev".to_string(),
                },
                bytes: Some(Bytes::from_static(b"content")),
            }))
            .collect();

        let out = apply_batch(&root, batch);
        for result in &out {
            assert!(
                matches!(result.kind, FsApplyResultKind::Success { .. }),
                "path: {} — {:?}",
                result.relative_path,
                result.kind
            );
        }
        for name in names {
            let path = root.join(OsStr::from_bytes(name));
            assert_eq!(
                std::fs::read(&path).expect("verbatim name written"),
                b"content",
                "name: {name:?}"
            );
        }
        // `a\b` (one backslash-named file) and `a/b` (directory a, file b)
        // coexist.
        assert!(root.join("a").join("b").exists());
    }

    #[cfg(unix)]
    #[test]
    fn write_through_symlinked_parent_is_rejected() {
        let temp = TempDir::new().expect("temp dir");
        let root = temp.path().join("root");
        let outside = temp.path().join("outside");
        std::fs::create_dir_all(&root).expect("create root");
        std::fs::create_dir_all(&outside).expect("create outside");
        std::os::unix::fs::symlink(&outside, root.join("link")).expect("plant symlink");

        let batch = vec![FsApplyWork {
            action: ReconciliationAction::Create {
                relative_path: "link/evil.txt".to_string(),
                content_hash: "hash".to_string(),
                last_seen_revision: "rev".to_string(),
            },
            bytes: Some(Bytes::from_static(b"pwned")),
        }];

        let out = apply_batch(&root, batch);
        assert!(matches!(out[0].kind, FsApplyResultKind::Error { .. }));
        assert!(!outside.join("evil.txt").exists());
    }

    #[cfg(unix)]
    #[test]
    fn write_through_symlinked_file_is_rejected() {
        let temp = TempDir::new().expect("temp dir");
        let root = temp.path().join("root");
        std::fs::create_dir_all(&root).expect("create root");
        let victim = temp.path().join("victim.txt");
        std::fs::write(&victim, b"original").expect("seed victim");
        std::os::unix::fs::symlink(&victim, root.join("link.txt")).expect("plant symlink");

        let batch = vec![FsApplyWork {
            action: ReconciliationAction::Update {
                relative_path: "link.txt".to_string(),
                old_content_hash: "old".to_string(),
                new_content_hash: "new".to_string(),
                last_seen_revision: "rev".to_string(),
            },
            bytes: Some(Bytes::from_static(b"pwned")),
        }];

        let out = apply_batch(&root, batch);
        assert!(matches!(out[0].kind, FsApplyResultKind::Error { .. }));
        assert_eq!(std::fs::read(&victim).expect("read victim"), b"original");
    }

    #[cfg(unix)]
    #[test]
    fn delete_through_symlinked_parent_is_rejected() {
        let temp = TempDir::new().expect("temp dir");
        let root = temp.path().join("root");
        let outside = temp.path().join("outside");
        std::fs::create_dir_all(&root).expect("create root");
        std::fs::create_dir_all(&outside).expect("create outside");
        std::fs::write(outside.join("victim.txt"), b"keep me").expect("seed victim");
        std::os::unix::fs::symlink(&outside, root.join("link")).expect("plant symlink");

        let batch = vec![FsApplyWork {
            action: ReconciliationAction::Delete {
                relative_path: "link/victim.txt".to_string(),
            },
            bytes: None,
        }];

        let out = apply_batch(&root, batch);
        assert!(matches!(out[0].kind, FsApplyResultKind::Error { .. }));
        assert!(outside.join("victim.txt").exists());
    }

    #[cfg(unix)]
    #[test]
    fn rename_cannot_move_files_out_of_the_root() {
        let temp = TempDir::new().expect("temp dir");
        let root = temp.path().join("root");
        let outside = temp.path().join("outside");
        std::fs::create_dir_all(&root).expect("create root");
        std::fs::create_dir_all(&outside).expect("create outside");
        std::fs::write(outside.join("victim.txt"), b"keep me").expect("seed victim");
        std::os::unix::fs::symlink(&outside, root.join("link")).expect("plant symlink");

        let batch = vec![FsApplyWork {
            action: ReconciliationAction::Rename {
                from_path: "link/victim.txt".to_string(),
                to_path: "mine.txt".to_string(),
                content_hash: "hash".to_string(),
                last_seen_revision: "rev".to_string(),
            },
            bytes: Some(Bytes::from_static(b"pwned")),
        }];

        let out = apply_batch(&root, batch);
        assert!(matches!(out[0].kind, FsApplyResultKind::Error { .. }));
        assert!(outside.join("victim.txt").exists());
        assert!(!root.join("mine.txt").exists());
    }

    #[cfg(unix)]
    #[test]
    fn rename_cannot_move_files_into_an_escaped_directory() {
        let temp = TempDir::new().expect("temp dir");
        let root = temp.path().join("root");
        let outside = temp.path().join("outside");
        std::fs::create_dir_all(&root).expect("create root");
        std::fs::create_dir_all(&outside).expect("create outside");
        std::fs::write(root.join("legit.txt"), b"content").expect("seed source");
        std::os::unix::fs::symlink(&outside, root.join("link")).expect("plant symlink");

        let batch = vec![FsApplyWork {
            action: ReconciliationAction::Rename {
                from_path: "legit.txt".to_string(),
                to_path: "link/stolen.txt".to_string(),
                content_hash: "hash".to_string(),
                last_seen_revision: "rev".to_string(),
            },
            bytes: Some(Bytes::from_static(b"pwned")),
        }];

        let out = apply_batch(&root, batch);
        assert!(matches!(out[0].kind, FsApplyResultKind::Error { .. }));
        assert!(!outside.join("stolen.txt").exists());
        assert!(root.join("legit.txt").exists());
    }
}
