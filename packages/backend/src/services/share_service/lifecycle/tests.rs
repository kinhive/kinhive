use super::*;

/// A purge of a root whose names are all stored as they are.
async fn purge_files(root: PathBuf, paths: Vec<String>) -> std::io::Result<()> {
    let policy = LocalNamePolicy::detect(&root);
    remove_materialized_files(root, paths, NameMapIndex::default(), policy).await
}

/// A mirrored path whose parent resolves through a directory symlink is
/// skipped, so the delete can never land outside the mirror root. Real
/// mirrored files are still removed.
///
/// Spec: specs/sync-reconciliation.md § "Peer Path Safety" [DOC-KEY-006]
/// Spec: specs/space-identity.md § "Space Purge" [SPACE-005]
#[tokio::test]
async fn purge_skips_mirrored_paths_resolving_through_symlinked_dirs() -> std::io::Result<()> {
    let mirror = tempfile::tempdir()?;
    let outside = tempfile::tempdir()?;
    std::fs::write(outside.path().join("victim.txt"), b"keep me")?;
    std::os::unix::fs::symlink(outside.path(), mirror.path().join("docs"))?;
    std::fs::write(mirror.path().join("real.txt"), b"mirrored")?;

    purge_files(
        mirror.path().to_path_buf(),
        vec!["docs/victim.txt".into(), "real.txt".into()],
    )
    .await?;

    assert!(
        outside.path().join("victim.txt").exists(),
        "purge must not delete through a symlinked parent"
    );
    assert!(
        !mirror.path().join("real.txt").exists(),
        "a real mirrored file is still deleted"
    );
    Ok(())
}

/// A mirrored path whose target is a symlink is refused as a whole: neither
/// the link nor its target is removed.
///
/// Spec: specs/sync-reconciliation.md § "Peer Path Safety" [DOC-KEY-006]
/// Spec: specs/space-identity.md § "Space Purge" [SPACE-005]
#[tokio::test]
async fn purge_skips_a_symlinked_mirrored_file() -> std::io::Result<()> {
    let mirror = tempfile::tempdir()?;
    let outside = tempfile::tempdir()?;
    std::fs::write(outside.path().join("victim.txt"), b"keep me")?;
    std::os::unix::fs::symlink(
        outside.path().join("victim.txt"),
        mirror.path().join("victim.txt"),
    )?;

    purge_files(mirror.path().to_path_buf(), vec!["victim.txt".into()]).await?;

    assert!(outside.path().join("victim.txt").exists());
    assert!(
        mirror
            .path()
            .join("victim.txt")
            .symlink_metadata()?
            .file_type()
            .is_symlink(),
        "a symlinked target is refused, not unlinked"
    );
    Ok(())
}

/// Mirrored files are deleted, emptied directories are pruned bottom-up, and
/// the root itself goes away when nothing else lives in it.
///
/// Spec: specs/space-identity.md § "Space Purge" [SPACE-005]
#[tokio::test]
async fn purge_deletes_files_prunes_dirs_and_removes_an_empty_root() -> std::io::Result<()> {
    let mirror = tempfile::tempdir()?;
    std::fs::create_dir_all(mirror.path().join("sub/deep"))?;
    std::fs::write(mirror.path().join("sub/deep/a.txt"), b"a")?;
    std::fs::write(mirror.path().join("top.txt"), b"t")?;

    purge_files(
        mirror.path().to_path_buf(),
        vec!["sub/deep/a.txt".into(), "top.txt".into()],
    )
    .await?;

    assert!(
        !mirror.path().exists(),
        "the mirror root is removed once it is empty"
    );
    Ok(())
}

/// Files the user keeps next to the mirror are left alone and keep the root
/// alive.
///
/// Spec: specs/space-identity.md § "Space Purge" [SPACE-005]
#[tokio::test]
async fn purge_keeps_local_only_files_and_their_root() -> std::io::Result<()> {
    let mirror = tempfile::tempdir()?;
    std::fs::write(mirror.path().join("mirrored.txt"), b"m")?;
    std::fs::write(mirror.path().join("mine.txt"), b"local")?;

    purge_files(mirror.path().to_path_buf(), vec!["mirrored.txt".into()]).await?;

    assert_eq!(std::fs::read(mirror.path().join("mine.txt"))?, b"local");
    Ok(())
}
