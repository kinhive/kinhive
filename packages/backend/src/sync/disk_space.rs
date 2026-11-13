//! Disk-space preflight for a read-mirror cycle.
//!
//! A cycle's plan carries a true byte total from its `meta:file:` entries. Before
//! the first blob is fetched that total is compared with the free space on the
//! filesystems the cycle writes to: the data dir (the blob store's copy) and the
//! mirror root (each destination's temporary file). A plan that cannot fit fails
//! once, naming required and available bytes, instead of one
//! `ContentFetchFailed` conflict per file with the rest of the plan still
//! attempted.
//!
//! `statvfs` is the only syscall and it is read-only: no blocks are reserved.
//! A reservation would need one file per destination, which contradicts the
//! temp-file-plus-rename contract and leaves litter behind after a crash, and the
//! plan can go stale while the cycle runs. The per-file `ENOSPC` path stays the
//! backstop.
//!
//! Spec: specs/sync-reconciliation.md § "Disk Preflight" (SYNC-011)

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::path::Path;

use crate::reconciler::ReconciliationAction;

/// Bytes available to an unprivileged writer on the filesystem holding `path`.
///
/// Reads `f_bavail` (blocks free for a non-root writer) rather than `f_bfree`,
/// because the reserve the kernel keeps for root is not available to this
/// process.
pub fn available_bytes(path: &Path) -> io::Result<u64> {
    use std::os::unix::ffi::OsStrExt;

    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains a NUL byte"))?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // POSIX leaves `f_frsize` optional; `f_bsize` is the fallback every
    // implementation fills in.
    let block_size = if stat.f_frsize > 0 {
        stat.f_frsize
    } else {
        stat.f_bsize
    };
    Ok((stat.f_bavail as u64).saturating_mul(block_size as u64))
}

/// `st_dev` of the filesystem holding `path`.
///
/// A path that does not exist yet answers for its nearest existing ancestor, so
/// a mirror root the cycle has still to create is measured against the
/// filesystem it will land on.
pub fn device_id(path: &Path) -> io::Result<u64> {
    use std::os::unix::fs::MetadataExt;

    let mut current = path;
    loop {
        match std::fs::metadata(current) {
            Ok(metadata) => return Ok(metadata.dev()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => match current.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => current = parent,
                _ => return Err(err),
            },
            Err(err) => return Err(err),
        }
    }
}

/// Sum of the file sizes a plan will write.
///
/// `Create`, `Update` and `Rename` each contribute their content size; a
/// `Rename` counts even though a successful rename writes nothing, because a
/// failed rename falls back to a write. A `Delete` contributes nothing.
///
/// A planned path with no `meta:file:` size entry is left out, so the total is a
/// lower bound and an unknown size never fails a cycle. A zero-byte file is a
/// known value and contributes 0.
pub fn plan_total(plan: &[ReconciliationAction], meta_sizes: &HashMap<String, u64>) -> u64 {
    plan.iter()
        .filter_map(planned_path)
        .filter_map(|relative_path| meta_sizes.get(relative_path))
        .fold(0u64, |total, size| total.saturating_add(*size))
}

fn planned_path(action: &ReconciliationAction) -> Option<&str> {
    match action {
        ReconciliationAction::Create { relative_path, .. }
        | ReconciliationAction::Update { relative_path, .. } => Some(relative_path),
        ReconciliationAction::Rename { to_path, .. } => Some(to_path),
        // Metadata-only actions write nothing.
        ReconciliationAction::Delete { .. }
        | ReconciliationAction::MarkAvailable { .. }
        | ReconciliationAction::MarkFreed { .. }
        | ReconciliationAction::Forget { .. } => None,
    }
}

/// Which filesystem a shortfall was measured on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortfallScope {
    /// The data dir and the mirror root resolve to one filesystem, so the
    /// requirement is twice the plan total: both copies persist after the cycle.
    SharedFilesystem,
    /// The data dir alone, on a filesystem of its own.
    DataDir,
    /// The mirror root alone, on a filesystem of its own.
    MirrorRoot,
}

impl fmt::Display for ShortfallScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SharedFilesystem => {
                f.write_str("the filesystem shared by the data dir and the mirror root")
            }
            Self::DataDir => f.write_str("the data dir"),
            Self::MirrorRoot => f.write_str("the mirror root"),
        }
    }
}

/// One filesystem that cannot hold what the cycle needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortfall {
    pub scope: ShortfallScope,
    pub required: u64,
    pub available: u64,
}

/// A cycle whose plan cannot fit on the filesystems it writes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreflightError {
    shortfalls: Vec<Shortfall>,
}

impl PreflightError {
    /// Every filesystem that came up short, in measurement order.
    pub fn shortfalls(&self) -> &[Shortfall] {
        &self.shortfalls
    }
}

impl fmt::Display for PreflightError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("disk preflight failed: the cycle")?;
        for (index, shortfall) in self.shortfalls.iter().enumerate() {
            if index > 0 {
                f.write_str(" and")?;
            }
            write!(
                f,
                " needs {} ({} bytes) on {}, but only {} ({} bytes) is available",
                format_bytes(shortfall.required),
                shortfall.required,
                shortfall.scope,
                format_bytes(shortfall.available),
                shortfall.available
            )?;
        }
        Ok(())
    }
}

impl std::error::Error for PreflightError {}

/// Fail when the plan's total does not fit on the filesystems the cycle writes
/// to.
///
/// `free` answers the bytes available on a path's filesystem; production passes
/// [`available_bytes`], and a test injects its own so a plan larger than the
/// injected free space fails without a mount.
pub fn preflight(
    plan: &[ReconciliationAction],
    meta_sizes: &HashMap<String, u64>,
    data_dir: &Path,
    mirror_root: &Path,
    free: impl Fn(&Path) -> io::Result<u64>,
) -> Result<(), PreflightError> {
    preflight_with_devices(plan, meta_sizes, data_dir, mirror_root, free, device_id)
}

/// [`preflight`] with filesystem identity injected as well.
///
/// `st_dev` cannot be faked without a second mount, so the device lookup is a
/// parameter too: the tests drive both the shared-filesystem and the
/// separate-filesystem shape without root.
pub fn preflight_with_devices(
    plan: &[ReconciliationAction],
    meta_sizes: &HashMap<String, u64>,
    data_dir: &Path,
    mirror_root: &Path,
    free: impl Fn(&Path) -> io::Result<u64>,
    device: impl Fn(&Path) -> io::Result<u64>,
) -> Result<(), PreflightError> {
    let total = plan_total(plan, meta_sizes);
    if total == 0 {
        return Ok(());
    }

    let data_device = measure_device(&device, data_dir);
    let mirror_device = measure_device(&device, mirror_root);
    // An unidentifiable filesystem is treated as shared: reserving for both
    // copies over-reserves, which is the safe direction.
    let shared = match (data_device, mirror_device) {
        (Some(data), Some(mirror)) => data == mirror,
        _ => true,
    };

    let mut shortfalls = Vec::new();
    if shared {
        let required = total.saturating_mul(2);
        match free(data_dir) {
            Ok(available) if available < required => shortfalls.push(Shortfall {
                scope: ShortfallScope::SharedFilesystem,
                required,
                available,
            }),
            Ok(_) => {}
            // An unmeasurable filesystem leaves the per-file `ENOSPC` backstop
            // in charge instead of failing a cycle on a probe.
            Err(err) => tracing::warn!(
                path = %data_dir.display(),
                error = %err,
                "disk preflight cannot measure the data dir's filesystem"
            ),
        }
    } else {
        for (scope, path) in [
            (ShortfallScope::DataDir, data_dir),
            (ShortfallScope::MirrorRoot, mirror_root),
        ] {
            match free(path) {
                Ok(available) if available < total => shortfalls.push(Shortfall {
                    scope,
                    required: total,
                    available,
                }),
                Ok(_) => {}
                Err(err) => tracing::warn!(
                    path = %path.display(),
                    error = %err,
                    "disk preflight cannot measure a filesystem"
                ),
            }
        }
    }

    if shortfalls.is_empty() {
        Ok(())
    } else {
        Err(PreflightError { shortfalls })
    }
}

fn measure_device(device: &impl Fn(&Path) -> io::Result<u64>, path: &Path) -> Option<u64> {
    match device(path) {
        Ok(id) => Some(id),
        Err(err) => {
            tracing::warn!(
                path = %path.display(),
                error = %err,
                "disk preflight cannot identify a filesystem"
            );
            None
        }
    }
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["KiB", "MiB", "GiB", "TiB", "PiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn create(relative_path: &str) -> ReconciliationAction {
        ReconciliationAction::Create {
            relative_path: relative_path.to_string(),
            content_hash: "hash".to_string(),
            last_seen_revision: "1".to_string(),
        }
    }

    fn update(relative_path: &str) -> ReconciliationAction {
        ReconciliationAction::Update {
            relative_path: relative_path.to_string(),
            old_content_hash: "old".to_string(),
            new_content_hash: "new".to_string(),
            last_seen_revision: "2".to_string(),
        }
    }

    fn rename(from_path: &str, to_path: &str) -> ReconciliationAction {
        ReconciliationAction::Rename {
            from_path: from_path.to_string(),
            to_path: to_path.to_string(),
            content_hash: "hash".to_string(),
            last_seen_revision: "3".to_string(),
        }
    }

    fn delete(relative_path: &str) -> ReconciliationAction {
        ReconciliationAction::Delete {
            relative_path: relative_path.to_string(),
        }
    }

    fn sizes(entries: &[(&str, u64)]) -> HashMap<String, u64> {
        entries
            .iter()
            .map(|(path, size)| (path.to_string(), *size))
            .collect()
    }

    fn paths() -> (PathBuf, PathBuf) {
        (PathBuf::from("/data"), PathBuf::from("/mirror"))
    }

    fn device_is(id: u64) -> impl Fn(&Path) -> io::Result<u64> {
        move |_| Ok(id)
    }

    fn free_per_path(data: u64, mirror: u64) -> impl Fn(&Path) -> io::Result<u64> {
        let (data_dir, mirror_root) = paths();
        move |path: &Path| {
            if path == data_dir {
                Ok(data)
            } else if path == mirror_root {
                Ok(mirror)
            } else {
                Err(io::Error::new(io::ErrorKind::NotFound, "unknown path"))
            }
        }
    }

    #[test]
    fn available_bytes_reports_a_plausible_number() {
        let dir = tempfile::tempdir().expect("temp dir");
        let available = available_bytes(dir.path()).expect("statvfs on a temp dir");
        assert!(
            available > 0,
            "a writable filesystem must report free bytes, got {available}"
        );
    }

    #[test]
    fn device_id_answers_for_a_path_that_does_not_exist_yet() {
        let dir = tempfile::tempdir().expect("temp dir");
        let missing = dir.path().join("not-created-yet");
        assert_eq!(
            device_id(&missing).expect("nearest existing ancestor"),
            device_id(dir.path()).expect("temp dir"),
            "a path the cycle still has to create belongs to its parent's filesystem"
        );
    }

    #[test]
    fn a_plan_that_fits_passes() {
        let (data_dir, mirror_root) = paths();
        let plan = [create("a.bin")];
        let meta_sizes = sizes(&[("a.bin", 400)]);
        // 2 x 400 fits in 1000 on the shared filesystem.
        preflight_with_devices(
            &plan,
            &meta_sizes,
            &data_dir,
            &mirror_root,
            free_per_path(1000, 1000),
            device_is(7),
        )
        .expect("a plan that fits must pass");
    }

    #[test]
    fn a_plan_larger_than_the_shared_filesystem_fails_naming_both_numbers() {
        let (data_dir, mirror_root) = paths();
        let plan = [create("a.bin")];
        let meta_sizes = sizes(&[("a.bin", 600)]);
        let error = preflight_with_devices(
            &plan,
            &meta_sizes,
            &data_dir,
            &mirror_root,
            free_per_path(1000, 1000),
            device_is(7),
        )
        .expect_err("two copies of 600 bytes do not fit in 1000");

        assert_eq!(
            error.shortfalls(),
            [Shortfall {
                scope: ShortfallScope::SharedFilesystem,
                required: 1200,
                available: 1000,
            }]
        );
        let message = error.to_string();
        assert!(
            message.contains("1200"),
            "the error must name the required bytes: {message}"
        );
        assert!(
            message.contains("1000"),
            "the error must name the available bytes: {message}"
        );
        assert!(
            message.contains("shared by the data dir and the mirror root"),
            "the error must name the filesystem: {message}"
        );
    }

    #[test]
    fn separate_filesystems_are_compared_individually() {
        let (data_dir, mirror_root) = paths();
        let plan = [create("a.bin")];
        let meta_sizes = sizes(&[("a.bin", 600)]);
        let device = |path: &Path| {
            if path == data_dir { Ok(1) } else { Ok(2) }
        };
        let error = preflight_with_devices(
            &plan,
            &meta_sizes,
            &data_dir,
            &mirror_root,
            free_per_path(1000, 500),
            device,
        )
        .expect_err("the mirror root cannot hold 600 bytes");

        assert_eq!(
            error.shortfalls(),
            [Shortfall {
                scope: ShortfallScope::MirrorRoot,
                required: 600,
                available: 500,
            }],
            "only the filesystem that is short may be reported, and each is compared against the plan total alone"
        );
    }

    #[test]
    fn both_separate_filesystems_can_be_reported_together() {
        let (data_dir, mirror_root) = paths();
        let plan = [create("a.bin")];
        let meta_sizes = sizes(&[("a.bin", 600)]);
        let device = |path: &Path| {
            if path == data_dir { Ok(1) } else { Ok(2) }
        };
        let error = preflight_with_devices(
            &plan,
            &meta_sizes,
            &data_dir,
            &mirror_root,
            free_per_path(100, 200),
            device,
        )
        .expect_err("neither filesystem fits the plan");

        assert_eq!(
            error.shortfalls(),
            [
                Shortfall {
                    scope: ShortfallScope::DataDir,
                    required: 600,
                    available: 100,
                },
                Shortfall {
                    scope: ShortfallScope::MirrorRoot,
                    required: 600,
                    available: 200,
                },
            ]
        );
    }

    #[test]
    fn a_plan_with_no_size_entry_is_a_lower_bound() {
        let (data_dir, mirror_root) = paths();
        let plan = [create("known.bin"), create("unknown.bin")];
        let meta_sizes = sizes(&[("known.bin", 100)]);
        assert_eq!(
            plan_total(&plan, &meta_sizes),
            100,
            "a path with no meta:file: size entry must not count as zero bytes of the plan"
        );
        preflight_with_devices(
            &plan,
            &meta_sizes,
            &data_dir,
            &mirror_root,
            free_per_path(1000, 1000),
            device_is(7),
        )
        .expect("an unknown size must not fail a cycle");
    }

    #[test]
    fn a_zero_byte_file_contributes_nothing() {
        let plan = [create("empty.txt")];
        let meta_sizes = sizes(&[("empty.txt", 0)]);
        assert_eq!(plan_total(&plan, &meta_sizes), 0);
    }

    #[test]
    fn every_action_that_writes_counts_its_content_size() {
        let plan = [
            create("new.bin"),
            update("changed.bin"),
            rename("old.bin", "moved.bin"),
            delete("gone.bin"),
        ];
        let meta_sizes = sizes(&[
            ("new.bin", 10),
            ("changed.bin", 20),
            ("moved.bin", 30),
            ("gone.bin", 40),
        ]);
        assert_eq!(
            plan_total(&plan, &meta_sizes),
            60,
            "create, update and rename count; a delete writes nothing"
        );
    }

    #[test]
    fn an_empty_plan_passes_without_measuring_anything() {
        let (data_dir, mirror_root) = paths();
        let free = |_: &Path| -> io::Result<u64> {
            panic!("an empty plan must not touch the filesystem");
        };
        let device = |_: &Path| -> io::Result<u64> { panic!("an empty plan must not be measured") };
        preflight_with_devices(&[], &HashMap::new(), &data_dir, &mirror_root, free, device)
            .expect("nothing to write always fits");
    }

    #[test]
    fn an_unmeasurable_filesystem_does_not_block_the_cycle() {
        let (data_dir, mirror_root) = paths();
        let plan = [create("a.bin")];
        let meta_sizes = sizes(&[("a.bin", 600)]);
        let free = |_: &Path| -> io::Result<u64> {
            Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"))
        };
        preflight_with_devices(
            &plan,
            &meta_sizes,
            &data_dir,
            &mirror_root,
            free,
            device_is(7),
        )
        .expect("a probe that cannot answer must leave the per-file ENOSPC backstop in charge");
    }
}
