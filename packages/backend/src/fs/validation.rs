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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootPathPurpose {
    ShareSource,
    DownloadTarget,
}

pub fn load_mount_descriptors() -> Result<Vec<MountDescriptor>> {
    let raw = std::fs::read_to_string("/proc/self/mounts")?;
    let mounts = parse_mount_descriptors(&raw);
    let system_roots = collect_system_mount_roots(&mounts);
    Ok(filter_display_mounts(mounts, &system_roots))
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

    if mount.is_read_only {
        return Err(anyhow!(match purpose {
            RootPathPurpose::ShareSource =>
                format!("share source is on read-only mount {}", mount.target),
            RootPathPurpose::DownloadTarget =>
                format!("download target is on read-only mount {}", mount.target),
        }));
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

fn collect_system_mount_roots(mounts: &[MountDescriptor]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = mounts
        .iter()
        .filter(|mount| is_excluded_mount_type(&mount.fs_type))
        .map(|mount| PathBuf::from(&mount.target))
        .collect();
    roots.sort();
    roots.dedup();
    roots
}

fn filter_display_mounts(
    mounts: Vec<MountDescriptor>,
    system_roots: &[PathBuf],
) -> Vec<MountDescriptor> {
    mounts
        .into_iter()
        .filter(|mount| !is_excluded_mount_type(&mount.fs_type))
        .filter(|mount| {
            let target = Path::new(&mount.target);
            !system_roots.iter().any(|root| target.starts_with(root))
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
        RootPathPurpose, filter_display_mounts, parse_mount_descriptors,
        validate_root_path_with_mounts,
    };
    use tempfile::tempdir;

    #[test]
    fn parse_mount_descriptors_filters_system_filesystems() {
        let mounts = filter_display_mounts(
            parse_mount_descriptors(
                "/dev/root / ext4 rw 0 0\nproc /proc proc rw 0 0\nsysfs /sys sysfs ro 0 0\n",
            ),
            &[
                std::path::PathBuf::from("/proc"),
                std::path::PathBuf::from("/sys"),
            ],
        );

        assert_eq!(mounts.len(), 1);
        assert_eq!(mounts[0].target, "/");
        assert_eq!(mounts[0].fs_type, "ext4");
    }

    #[test]
    fn filter_display_mounts_excludes_nested_system_targets() {
        let mounts = parse_mount_descriptors(
            "/dev/root / ext4 rw 0 0\nproc /proc proc rw 0 0\ntmpfs /proc/acpi tmpfs ro 0 0\n",
        );
        let filtered = filter_display_mounts(mounts, &[std::path::PathBuf::from("/proc")]);

        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].target, "/");
    }

    #[test]
    fn validate_root_path_rejects_read_only_mounts() {
        let temp = tempdir().expect("tempdir");
        let mounts = parse_mount_descriptors(&format!(
            "/dev/root {} ext4 ro 0 0\n",
            temp.path().display()
        ));

        let err =
            validate_root_path_with_mounts(temp.path(), RootPathPurpose::DownloadTarget, &mounts)
                .expect_err("read-only mount should be rejected");

        assert!(err.to_string().contains("read-only mount"));
    }
}
