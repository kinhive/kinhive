//! Strict validation and root-containment for peer-controlled relative paths.
//!
//! Every path that arrives from a remote peer is attacker-controlled. Before it
//! is joined onto a local mirror root it must be parsed into a
//! [`SafeRelativePath`], and the resulting filesystem location must be checked
//! against a [`SafeRoot`] so that symlinks cannot redirect writes outside the
//! root either.

use std::fmt;
use std::path::{Path, PathBuf};

const MAX_PATH_BYTES: usize = 4096;
const MAX_COMPONENT_BYTES: usize = 255;

/// A peer-supplied relative path, validated and normalized.
///
/// The value is never empty and consists only of ordinary `/`-separated
/// components: no `.` or `..` segments, no absolute root, no NUL bytes,
/// backslashes or colons. Joining it onto any root can therefore never escape
/// that root lexically.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SafeRelativePath(String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SafePathError {
    Empty,
    Absolute,
    ParentDir,
    Backslash,
    Nul,
    Colon,
    TooLong,
}

impl fmt::Display for SafePathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "path is empty"),
            Self::Absolute => write!(f, "path is absolute"),
            Self::ParentDir => write!(f, "path contains a '..' segment"),
            Self::Backslash => write!(f, "path contains a backslash"),
            Self::Nul => write!(f, "path contains a NUL byte"),
            Self::Colon => write!(
                f,
                "path contains a colon (Windows drive letters and NTFS alternate data streams)"
            ),
            Self::TooLong => write!(f, "path or path segment is too long"),
        }
    }
}

impl std::error::Error for SafePathError {}

impl SafeRelativePath {
    /// Validate `input` and normalize it to `/`-separated components.
    ///
    /// Leading, duplicate and trailing separators and `.` segments are dropped;
    /// anything that could redirect the path (`..`, absolute roots, backslashes,
    /// colons, NUL) is rejected instead of being normalized away.
    pub fn parse(input: &str) -> Result<Self, SafePathError> {
        if input.is_empty() {
            return Err(SafePathError::Empty);
        }
        if input.contains('\0') {
            return Err(SafePathError::Nul);
        }
        if input.contains('\\') {
            return Err(SafePathError::Backslash);
        }
        if input.contains(':') {
            return Err(SafePathError::Colon);
        }
        if input.starts_with('/') {
            return Err(SafePathError::Absolute);
        }
        if input.len() > MAX_PATH_BYTES {
            return Err(SafePathError::TooLong);
        }

        let mut components: Vec<&str> = Vec::new();
        for segment in input.split('/') {
            match segment {
                "" | "." => continue,
                ".." => return Err(SafePathError::ParentDir),
                segment => {
                    if segment.len() > MAX_COMPONENT_BYTES {
                        return Err(SafePathError::TooLong);
                    }
                    components.push(segment);
                }
            }
        }
        if components.is_empty() {
            return Err(SafePathError::Empty);
        }

        Ok(Self(components.join("/")))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn as_path(&self) -> &Path {
        Path::new(&self.0)
    }
}

impl fmt::Display for SafeRelativePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug)]
pub enum ContainmentError {
    EscapesRoot(PathBuf),
    NotADirectory(PathBuf),
    Io(std::io::Error),
}

impl fmt::Display for ContainmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EscapesRoot(path) => {
                write!(
                    f,
                    "path resolves outside the mirror root: {}",
                    path.display()
                )
            }
            Self::NotADirectory(path) => {
                write!(f, "path component is not a directory: {}", path.display())
            }
            Self::Io(err) => write!(f, "filesystem check failed: {err}"),
        }
    }
}

impl std::error::Error for ContainmentError {}

/// A filesystem root that validated peer paths may be materialized under.
///
/// Checks run against the real filesystem, so symlink escapes are caught in
/// addition to the lexical guarantees of [`SafeRelativePath`].
pub struct SafeRoot {
    canonical_root: PathBuf,
}

impl SafeRoot {
    /// Anchor the root by resolving it to its canonical filesystem location.
    pub fn new(root: &Path) -> std::io::Result<Self> {
        let canonical_root = std::fs::canonicalize(root)?;
        Ok(Self { canonical_root })
    }

    pub fn canonical(&self) -> &Path {
        &self.canonical_root
    }

    /// Join a validated path onto the root. The result cannot leave the root
    /// lexically; call [`Self::prepare_write_target`] or [`Self::verify_parent`]
    /// before touching it.
    pub fn join(&self, relative_path: &SafeRelativePath) -> PathBuf {
        self.canonical_root.join(relative_path.as_str())
    }

    /// Create any missing parent directories of `full` and verify that the whole
    /// chain stays inside the root, including through symlinks.
    pub fn ensure_parent(&self, full: &Path) -> Result<(), ContainmentError> {
        self.walk_parents(full, true)
    }

    /// Verify that the parent directory of `full` stays inside the root.
    ///
    /// A missing parent chain is accepted: nothing exists that could escape, and
    /// the pending operation will fail with `NotFound` on its own.
    pub fn verify_parent(&self, full: &Path) -> Result<(), ContainmentError> {
        self.walk_parents(full, false)
    }

    /// Verify that writing to `full` cannot be redirected outside the root
    /// through an existing symlink.
    pub fn verify_target(&self, full: &Path) -> Result<(), ContainmentError> {
        match std::fs::symlink_metadata(full) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                let resolved = std::fs::canonicalize(full)
                    .map_err(|_| ContainmentError::EscapesRoot(full.to_path_buf()))?;
                if resolved.starts_with(&self.canonical_root) {
                    Ok(())
                } else {
                    Err(ContainmentError::EscapesRoot(full.to_path_buf()))
                }
            }
            Ok(_) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(ContainmentError::Io(err)),
        }
    }

    /// Full pre-write check: create the parent chain under the root and make
    /// sure the write target itself is not a symlink escaping it.
    pub fn prepare_write_target(&self, full: &Path) -> Result<(), ContainmentError> {
        self.ensure_parent(full)?;
        self.verify_target(full)
    }

    fn walk_parents(&self, full: &Path, create: bool) -> Result<(), ContainmentError> {
        let Some(parent) = full.parent() else {
            return Ok(());
        };
        let relative = parent
            .strip_prefix(&self.canonical_root)
            .map_err(|_| ContainmentError::EscapesRoot(full.to_path_buf()))?;

        let mut current = self.canonical_root.clone();
        for component in relative.components() {
            current.push(component);
            match std::fs::symlink_metadata(&current) {
                Ok(metadata) if metadata.file_type().is_symlink() => {
                    let resolved = std::fs::canonicalize(&current)
                        .map_err(|_| ContainmentError::EscapesRoot(current.clone()))?;
                    if !resolved.starts_with(&self.canonical_root) || !resolved.is_dir() {
                        return Err(ContainmentError::EscapesRoot(current.clone()));
                    }
                }
                Ok(metadata) if metadata.is_dir() => {}
                Ok(_) => return Err(ContainmentError::NotADirectory(current.clone())),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    if !create {
                        return Ok(());
                    }
                    if let Err(err) = std::fs::create_dir(&current)
                        && err.kind() != std::io::ErrorKind::AlreadyExists
                    {
                        return Err(ContainmentError::Io(err));
                    }
                    let resolved = std::fs::canonicalize(&current)
                        .map_err(|_| ContainmentError::EscapesRoot(current.clone()))?;
                    if !resolved.starts_with(&self.canonical_root) || !resolved.is_dir() {
                        return Err(ContainmentError::EscapesRoot(current.clone()));
                    }
                }
                Err(err) => return Err(ContainmentError::Io(err)),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{SafePathError, SafeRelativePath};

    #[test]
    fn accepts_and_normalizes_benign_relative_paths() {
        for (input, expected) in [
            ("a.txt", "a.txt"),
            ("photos/vacation.jpg", "photos/vacation.jpg"),
            ("./a.txt", "a.txt"),
            ("a/./b.txt", "a/b.txt"),
            ("a//b.txt", "a/b.txt"),
            ("a/b.txt/", "a/b.txt"),
            ("./a/./b/./c.txt", "a/b/c.txt"),
        ] {
            let parsed = SafeRelativePath::parse(input).expect(input);
            assert_eq!(parsed.as_str(), expected, "input: {input}");
        }
    }

    #[test]
    fn rejects_hostile_relative_paths() {
        for (input, expected) in [
            ("", SafePathError::Empty),
            (".", SafePathError::Empty),
            ("./", SafePathError::Empty),
            ("/", SafePathError::Absolute),
            ("/etc/passwd", SafePathError::Absolute),
            ("//etc/passwd", SafePathError::Absolute),
            ("..", SafePathError::ParentDir),
            ("../escape.txt", SafePathError::ParentDir),
            ("a/../../escape.txt", SafePathError::ParentDir),
            ("a/b/..", SafePathError::ParentDir),
            ("..\\escape.txt", SafePathError::Backslash),
            ("a\\b", SafePathError::Backslash),
            ("C:/Windows/system32", SafePathError::Colon),
            ("C:evil.txt", SafePathError::Colon),
            ("a:b", SafePathError::Colon),
            ("ads.txt:hidden", SafePathError::Colon),
            ("nul\0byte", SafePathError::Nul),
            ("a/\0/b", SafePathError::Nul),
        ] {
            assert_eq!(
                SafeRelativePath::parse(input),
                Err(expected),
                "input: {input:?}"
            );
        }
    }

    #[test]
    fn rejects_oversized_paths() {
        let long_segment = "x".repeat(256);
        assert_eq!(
            SafeRelativePath::parse(&long_segment),
            Err(SafePathError::TooLong)
        );

        let long_path: String = std::iter::repeat_n("abcd/", 1024).collect();
        assert_eq!(
            SafeRelativePath::parse(long_path.trim_end_matches('/')),
            Err(SafePathError::TooLong)
        );
    }

    /// No combination of hostile segments may ever produce a path that leaves
    /// the root it is joined onto.
    #[test]
    fn hostile_segment_combinations_never_escape_the_root() {
        let segments = ["", ".", "..", "a", "C:", "\\", "\0", "//", "/etc", "x"];
        let separators = ["/", "\\", "//"];
        let mut checked = 0usize;

        for first in segments {
            for second in segments {
                for separator in separators {
                    let input = format!("{first}{separator}{second}");
                    if let Ok(parsed) = SafeRelativePath::parse(&input) {
                        let normalized = parsed.as_str();
                        assert!(!normalized.is_empty(), "input: {input:?}");
                        assert!(!normalized.starts_with('/'), "input: {input:?}");
                        assert!(!normalized.ends_with('/'), "input: {input:?}");
                        for segment in normalized.split('/') {
                            assert!(!segment.is_empty(), "input: {input:?}");
                            assert_ne!(segment, ".", "input: {input:?}");
                            assert_ne!(segment, "..", "input: {input:?}");
                            assert!(!segment.contains('\\'), "input: {input:?}");
                            assert!(!segment.contains(':'), "input: {input:?}");
                            assert!(!segment.contains('\0'), "input: {input:?}");
                        }
                    }
                    checked += 1;
                }
            }
        }
        assert_eq!(checked, segments.len() * segments.len() * separators.len());
    }
}
