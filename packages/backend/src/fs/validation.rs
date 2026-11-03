use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};

const EXCLUDED_MOUNT_FS_TYPES: &[&str] = &[
    "autofs",
    "bpf",
    "binfmt_misc",
    "cgroup",
    "cgroup2",
    "configfs",
    "debugfs",
    "devpts",
    "devtmpfs",
    "fusectl",
    "hugetlbfs",
    "mqueue",
    "nsfs",
    "proc",
    "pstore",
    "ramfs",
    "securityfs",
    "sysfs",
    "tracefs",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountDescriptor {
    pub source: String,
    pub target: String,
    pub fs_type: String,
    pub is_read_only: bool,
}

impl MountDescriptor {
    /// Whether the mount target is a directory in this process's filesystem view.
    ///
    /// `/proc/self/mounts` records a mount's source and target but not the kind
    /// of entry it is attached to, so the answer comes from the target itself.
    /// A target that cannot be inspected is not reported as a directory.
    pub fn is_directory(&self) -> bool {
        std::fs::metadata(&self.target).is_ok_and(|metadata| metadata.is_dir())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootPathPurpose {
    ShareSource,
    DownloadTarget,
}

pub fn load_mount_descriptors() -> Result<Vec<MountDescriptor>> {
    let raw = std::fs::read_to_string("/proc/self/mounts")?;
    let mounts = parse_mount_descriptors(&raw);
    Ok(filter_display_mounts(mounts))
}

pub fn validate_root_path(path: &Path, purpose: RootPathPurpose) -> Result<()> {
    let raw = std::fs::read_to_string("/proc/self/mounts")?;
    let mounts = parse_mount_descriptors(&raw);
    validate_root_path_with_mounts(path, purpose, &mounts)
}

fn validate_root_path_with_mounts(
    path: &Path,
    purpose: RootPathPurpose,
    mounts: &[MountDescriptor],
) -> Result<()> {
    if path.as_os_str().is_empty() {
        return Err(anyhow!("path is empty"));
    }

    let existing_anchor = nearest_existing_ancestor(path)
        .ok_or_else(|| anyhow!("path does not exist and has no existing parent"))?;
    let canonical_anchor = std::fs::canonicalize(&existing_anchor)
        .map_err(|err| anyhow!("failed to inspect {}: {}", existing_anchor.display(), err))?;

    let mount = find_mount_for_path(&canonical_anchor, mounts).ok_or_else(|| {
        anyhow!(
            "no visible mount information for {}",
            canonical_anchor.display()
        )
    })?;

    // A read-only source is a supported configuration: the share publishes
    // from it and never applies remote content back (specs/watcher-behavior.md
    // § "Read-Only Source Roots"). A mirror target must be writable.
    if mount.is_read_only && purpose == RootPathPurpose::DownloadTarget {
        return Err(anyhow!(
            "download target is on read-only mount {}",
            mount.target
        ));
    }

    if is_excluded_mount_type(&mount.fs_type) {
        return Err(anyhow!(match purpose {
            RootPathPurpose::ShareSource => format!(
                "share source is on unsupported system mount type {}",
                mount.fs_type
            ),
            RootPathPurpose::DownloadTarget => format!(
                "download target is on unsupported system mount type {}",
                mount.fs_type
            ),
        }));
    }

    match std::fs::metadata(path) {
        Ok(metadata) => {
            if !metadata.is_dir() {
                return Err(anyhow!("path must be a directory"));
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            if purpose == RootPathPurpose::ShareSource {
                return Err(anyhow!("share source directory must already exist"));
            }
        }
        Err(err) => {
            return Err(anyhow!("failed to inspect {}: {}", path.display(), err));
        }
    }

    Ok(())
}

/// Whether this process may create or modify entries under `path`.
///
/// A missing path answers for its nearest existing ancestor, so a download
/// target the sync loop still has to create counts as writable. `access(2)`
/// reports `EROFS` for a read-only mount and `EACCES` without write permission,
/// so one call covers both ways a root becomes read-only without touching the
/// filesystem to find out.
pub fn is_writable_root(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;

    let mut current = path;
    loop {
        let Ok(c_path) = std::ffi::CString::new(current.as_os_str().as_bytes()) else {
            return false;
        };
        if unsafe { libc::access(c_path.as_ptr(), libc::W_OK) } == 0 {
            return true;
        }
        if std::io::Error::last_os_error().kind() != std::io::ErrorKind::NotFound {
            return false;
        }
        match current.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => current = parent,
            _ => return false,
        }
    }
}

fn parse_mount_descriptors(raw: &str) -> Vec<MountDescriptor> {
    let mut mounts = Vec::new();

    for line in raw.lines() {
        let mut parts = line.split_whitespace();
        let Some(source) = parts.next() else {
            continue;
        };
        let Some(target) = parts.next() else {
            continue;
        };
        let Some(fs_type) = parts.next() else {
            continue;
        };
        let Some(options) = parts.next() else {
            continue;
        };

        mounts.push(MountDescriptor {
            source: decode_mount_field(source),
            target: decode_mount_field(target),
            fs_type: decode_mount_field(fs_type),
            is_read_only: options.split(',').any(|opt| opt == "ro"),
        });
    }

    mounts.sort_by(|a, b| a.target.cmp(&b.target));
    mounts.dedup_by(|a, b| a.target == b.target && a.source == b.source && a.fs_type == b.fs_type);
    mounts
}

fn decode_mount_field(value: &str) -> String {
    value
        .replace(r#"\040"#, " ")
        .replace(r#"\011"#, "\t")
        .replace(r#"\012"#, "\n")
        .replace(r#"\134"#, r#"\"#)
}

fn is_excluded_mount_type(fs_type: &str) -> bool {
    EXCLUDED_MOUNT_FS_TYPES.contains(&fs_type)
}

fn filter_display_mounts(mounts: Vec<MountDescriptor>) -> Vec<MountDescriptor> {
    mounts
        .into_iter()
        .filter(|mount| {
            // Heuristic: a mount represents real storage if its source is a
            // block-device path (/dev/*) or a remote/network mount (host:path).
            // This naturally excludes tmpfs, proc, sysfs, overlay, cgroup, etc.
            // without maintaining a hardcoded exclusion list.
            let src = &mount.source;
            src.starts_with("/dev/") || (src.contains(':') && !src.starts_with("none:"))
        })
        .collect()
}

fn nearest_existing_ancestor(path: &Path) -> Option<PathBuf> {
    let mut current = path.to_path_buf();
    loop {
        if current.exists() {
            return Some(current);
        }
        if !current.pop() {
            return None;
        }
    }
}

fn find_mount_for_path<'a>(
    path: &Path,
    mounts: &'a [MountDescriptor],
) -> Option<&'a MountDescriptor> {
    mounts
        .iter()
        .filter(|mount| path.starts_with(Path::new(&mount.target)))
        .max_by_key(|mount| Path::new(&mount.target).components().count())
}

#[cfg(test)]
mod tests {
    use super::{
        MountDescriptor, RootPathPurpose, filter_display_mounts, is_writable_root,
        parse_mount_descriptors, validate_root_path_with_mounts,
    };
    use std::path::Path;
    use tempfile::tempdir;

    #[test]
    fn parse_mount_descriptors_filters_system_filesystems() {
        let mounts = filter_display_mounts(parse_mount_descriptors(
            "/dev/root / ext4 rw 0 0\nproc /proc proc rw 0 0\nsysfs /sys sysfs ro 0 0\n",
        ));

        assert_eq!(mounts.len(), 1);
        assert_eq!(mounts[0].target, "/");
        assert_eq!(mounts[0].fs_type, "ext4");
    }

    #[test]
    fn filter_display_mounts_excludes_nested_system_targets() {
        let mounts = parse_mount_descriptors(
            "/dev/root / ext4 rw 0 0\nproc /proc proc rw 0 0\ntmpfs /proc/acpi tmpfs ro 0 0\n",
        );
        let filtered = filter_display_mounts(mounts);

        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].target, "/");
    }

    #[test]
    fn validate_root_path_rejects_read_only_download_targets() {
        let temp = tempdir().expect("tempdir");
        let mounts = parse_mount_descriptors(&format!(
            "/dev/root {} ext4 ro 0 0\n",
            temp.path().display()
        ));

        let err =
            validate_root_path_with_mounts(temp.path(), RootPathPurpose::DownloadTarget, &mounts)
                .expect_err("a read-only mirror target must be rejected");

        assert!(err.to_string().contains("read-only mount"));
    }

    #[test]
    fn validate_root_path_accepts_read_only_share_sources() {
        let temp = tempdir().expect("tempdir");
        let mounts = parse_mount_descriptors(&format!(
            "/dev/root {} ext4 ro 0 0\n",
            temp.path().display()
        ));

        validate_root_path_with_mounts(temp.path(), RootPathPurpose::ShareSource, &mounts)
            .expect("a read-only share source is served in publish-only mode");
    }

    #[test]
    fn is_writable_root_tracks_permission_bits() {
        let temp = tempdir().expect("tempdir");
        assert!(is_writable_root(temp.path()));

        let mut perms = std::fs::metadata(temp.path())
            .expect("metadata")
            .permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            perms.set_mode(0o555);
        }
        std::fs::set_permissions(temp.path(), perms).expect("chmod");

        // Root ignores the permission bits, so only assert the non-root answer.
        let non_root = unsafe { libc::geteuid() } != 0;
        if non_root {
            assert!(!is_writable_root(temp.path()));
            assert!(
                !is_writable_root(&temp.path().join("not-yet-created")),
                "a missing leaf answers for its read-only parent"
            );
        }
    }

    #[test]
    fn is_writable_root_answers_for_a_missing_leaf() {
        let temp = tempdir().expect("tempdir");
        assert!(is_writable_root(
            &temp.path().join("mirror/not-yet-created")
        ));
    }

    #[test]
    fn mount_descriptor_reports_directory_targets_from_the_filesystem() {
        let temp = tempdir().expect("tempdir");
        let folder = temp.path().join("v1.2-archive");
        std::fs::create_dir(&folder).expect("create folder");
        let file = temp.path().join("hosts");
        std::fs::write(&file, "").expect("create file");

        let descriptor = |target: &Path| MountDescriptor {
            source: "/dev/root".to_string(),
            target: target.to_string_lossy().into_owned(),
            fs_type: "ext4".to_string(),
            is_read_only: false,
        };

        assert!(descriptor(&folder).is_directory());
        assert!(!descriptor(&file).is_directory());
        assert!(!descriptor(&temp.path().join("absent")).is_directory());
    }
}
