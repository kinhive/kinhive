//! Wire-path validation and root-containment for peer-controlled relative paths.
//!
//! Every path that arrives from a remote peer is attacker-controlled. Before it
//! is joined onto a local mirror root it must be parsed into a
//! [`SafeRelativePath`], and the resulting filesystem location must be checked
//! against a [`SafeRoot`] so that symlinks cannot redirect writes outside the
//! root either.
//!
//! The wire grammar is TB-DOC-KEY v2 (Story 71): a wire path is a byte string,
//! and everything a given operating system legitimately allows as a file name
//! is legal on the wire — `\`, `:`, control characters, trailing dots or
//! spaces, reserved Windows device names and non-UTF-8 bytes all round-trip.
//! Only cage escapes are forbidden: anything that could make a join leave the
//! mirror root (`..`, absolute paths, empty segments, NUL) plus the wire
//! bounds. Parsing is canonical-only: a non-canonical key is rejected, never
//! normalized, so one wire path maps to exactly one local name.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

/// Maximum length of a single wire path segment, in bytes.
///
/// 1020 bytes covers 255 UTF-16 units of a Windows or macOS name at up to 3
/// UTF-8 bytes per unit, which a 255-byte limit would reject.
pub const MAX_SEGMENT_BYTES: usize = 1020;

/// Maximum total length of a wire path payload, in bytes (separators included).
pub const MAX_PATH_BYTES: usize = 16 * 1024;

/// Maximum number of segments in a wire path (the depth bound).
pub const MAX_DEPTH: usize = 256;

/// A peer-supplied wire path that passed the canonical TB-DOC-KEY v2 grammar.
///
/// The value wraps the raw wire bytes: they are not required to be UTF-8. It is
/// never empty and consists only of non-empty `/`-separated segments: no `.`,
/// `..` or empty segment, no leading or trailing separator, no NUL byte, and
/// within the wire bounds. Joining it onto any root can therefore never escape
/// that root lexically.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SafeRelativePath(Vec<u8>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SafePathError {
    /// The payload is empty.
    Empty,
    /// The payload contains a NUL byte (C APIs truncate at NUL).
    Nul,
    /// The payload starts with `/` (absolute in the wire's `/` model).
    Absolute,
    /// The payload contains a `.` segment (non-canonical).
    CurrentDir,
    /// The payload contains a `..` segment (path traversal).
    ParentDir,
    /// The payload contains an empty segment (non-canonical `//`, or a leading
    /// or trailing `/`).
    EmptySegment,
    /// A segment exceeds [`MAX_SEGMENT_BYTES`] or the payload exceeds
    /// [`MAX_PATH_BYTES`].
    TooLong,
    /// The payload has more than [`MAX_DEPTH`] segments.
    TooDeep,
    /// The wire bytes are not valid UTF-8 and cannot be represented as a local
    /// name on this platform (see [`SafeRelativePath::to_local_path`]).
    NonUtf8,
    /// The name is legal on the wire but this platform's OS would reinterpret
    /// it (separator, drive or stream colon, reserved device name, trailing
    /// dot or space); the per-OS name policy must map or refuse it before
    /// materialization (see [`SafeRelativePath::to_local_path`]).
    UnsafeLocalName,
}

impl fmt::Display for SafePathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "path is empty"),
            Self::Nul => write!(f, "path contains a NUL byte"),
            Self::Absolute => write!(f, "path is absolute"),
            Self::CurrentDir => write!(f, "path contains a '.' segment (non-canonical)"),
            Self::ParentDir => write!(f, "path contains a '..' segment"),
            Self::EmptySegment => write!(
                f,
                "path contains an empty segment (non-canonical separator placement)"
            ),
            Self::TooLong => write!(f, "path or path segment is too long"),
            Self::TooDeep => write!(f, "path has too many segments"),
            Self::NonUtf8 => write!(
                f,
                "path contains bytes that are not valid UTF-8 and cannot be stored as a local name on this platform"
            ),
            Self::UnsafeLocalName => write!(
                f,
                "path contains a name this platform would reinterpret; it needs per-OS name mapping before materialization"
            ),
        }
    }
}

impl std::error::Error for SafePathError {}

impl SafeRelativePath {
    /// Validate `input` against the canonical TB-DOC-KEY v2 grammar.
    ///
    /// On success the value is the identity of `input`: non-canonical forms
    /// (`a//b`, `./a/b`, `a/b/`, a leading `/`) are rejected rather than
    /// normalized away, so distinct keys can never map to one local name.
    ///
    /// Rejected: empty payloads, NUL, absolute paths, `.` and `..` segments,
    /// empty segments, and over-limit payloads (see [`MAX_SEGMENT_BYTES`],
    /// [`MAX_PATH_BYTES`], [`MAX_DEPTH`]). Everything else is legal — in
    /// particular `\`, `:`, control characters, trailing dots or spaces,
    /// reserved Windows device names and non-UTF-8 bytes, because any of those
    /// can be a legitimate file name on some operating system.
    pub fn parse(input: &[u8]) -> Result<Self, SafePathError> {
        if input.is_empty() {
            return Err(SafePathError::Empty);
        }
        if input.contains(&0) {
            return Err(SafePathError::Nul);
        }
        if input.len() > MAX_PATH_BYTES {
            return Err(SafePathError::TooLong);
        }
        if input[0] == b'/' {
            return Err(SafePathError::Absolute);
        }

        let mut depth = 0usize;
        for segment in input.split(|&byte| byte == b'/') {
            if segment.is_empty() {
                return Err(SafePathError::EmptySegment);
            }
            match segment {
                b"." => return Err(SafePathError::CurrentDir),
                b".." => return Err(SafePathError::ParentDir),
                _ => {}
            }
            if segment.len() > MAX_SEGMENT_BYTES {
                return Err(SafePathError::TooLong);
            }
            depth += 1;
            if depth > MAX_DEPTH {
                return Err(SafePathError::TooDeep);
            }
        }

        Ok(Self(input.to_vec()))
    }

    /// The raw wire bytes (canonical: identical to the parsed input).
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Iterate the path's segments as raw name bytes.
    pub fn segments(&self) -> impl Iterator<Item = &[u8]> {
        self.0.split(|&byte| byte == b'/')
    }

    /// Lossy UTF-8 rendering for logs, conflict details and UI display.
    ///
    /// Never feed the result back into key or path construction: distinct wire
    /// paths can share one display string.
    pub fn to_display(&self) -> String {
        String::from_utf8_lossy(&self.0).into_owned()
    }

    /// Reconstruct the local filesystem path for this wire path.
    ///
    /// On Unix the wire bytes are the native name bytes, so the reconstruction
    /// is exact. On other platforms this is a conservative stand-in for the
    /// per-OS name policy: only names the platform treats verbatim are
    /// reconstructed (UTF-8, no separator or drive/stream colon, no reserved
    /// device name, no trailing dot or space); anything else is refused with
    /// [`SafePathError::UnsafeLocalName`] rather than passed raw to an OS that
    /// would reinterpret it. PUA mapping and collision aliases for those names
    /// are the materializer's job and are deliberately not performed here.
    pub fn to_local_path(&self) -> Result<PathBuf, SafePathError> {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            Ok(PathBuf::from(OsString::from_vec(self.0.clone())))
        }
        #[cfg(not(unix))]
        {
            let mut path = PathBuf::new();
            for segment in self.segments() {
                let segment = std::str::from_utf8(segment).map_err(|_| SafePathError::NonUtf8)?;
                if !is_verbatim_local_name(segment) {
                    return Err(SafePathError::UnsafeLocalName);
                }
                path.push(segment);
            }
            Ok(path)
        }
    }
}

impl fmt::Display for SafeRelativePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_display())
    }
}

/// Whether this platform treats `segment` exactly as written when it is used
/// as a single path component.
///
/// Conservative stand-in for the per-OS name policy (non-Unix only): refuses
/// anything an NT/Win32 path parser or the Win32 namespace would reinterpret
/// — separators, drive or stream colons, control characters, reserved device
/// names, and trailing dots or spaces (which are silently trimmed).
#[cfg(not(unix))]
fn is_verbatim_local_name(segment: &str) -> bool {
    if segment.is_empty()
        || segment.ends_with(['.', ' '])
        || segment.contains(['\\', ':', '\0'])
        || segment.chars().any(|ch| ch.is_control())
    {
        return false;
    }
    let base = segment.split('.').next().unwrap_or(segment);
    let base_upper = base.to_ascii_uppercase();
    let reserved = matches!(base_upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base_upper.len() == 4
            && (base_upper.starts_with("COM") || base_upper.starts_with("LPT"))
            && matches!(base_upper.as_bytes()[3], b'1'..=b'9'));
    !reserved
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
    pub fn join(&self, relative_path: &SafeRelativePath) -> Result<PathBuf, SafePathError> {
        Ok(self.canonical_root.join(relative_path.to_local_path()?))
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
    use super::{MAX_DEPTH, MAX_PATH_BYTES, MAX_SEGMENT_BYTES, SafePathError, SafeRelativePath};

    /// Table test: names that some operating system legitimately allows are
    /// legal on the wire, byte for byte.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-002)
    #[test]
    fn accepts_names_that_any_os_legitimately_allows() {
        let e_nfc = "caf\u{e9}.txt"; // NFC é
        let e_nfd = "cafe\u{301}.txt"; // NFD e + combining acute
        for input in [
            &b"a:b"[..],
            &b"a\\b"[..],
            &b"C:foo"[..],
            &b"a."[..],
            &b"a "[..],
            &b"CON.txt"[..],
            &b"x\ny"[..], // control character
            e_nfc.as_bytes(),
            e_nfd.as_bytes(),
            &[0x61, 0xFF, 0x62][..], // non-UTF-8 bytes
        ] {
            let parsed = SafeRelativePath::parse(input).expect("legal name");
            assert_eq!(parsed.as_bytes(), input, "input: {input:?}");
        }
    }

    /// Table test: cage escapes and non-canonical forms are rejected, never
    /// normalized.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-001)
    #[test]
    fn rejects_cage_escapes_and_non_canonical_forms() {
        for (input, expected) in [
            (&b""[..], SafePathError::Empty),
            (b"/a", SafePathError::Absolute),
            (b"..", SafePathError::ParentDir),
            (b"a/../b", SafePathError::ParentDir),
            (b"a//b", SafePathError::EmptySegment),
            (b"./a", SafePathError::CurrentDir),
            (b"a/", SafePathError::EmptySegment),
            (b"a/./b", SafePathError::CurrentDir),
            (b"a\0b", SafePathError::Nul),
        ] {
            assert_eq!(
                SafeRelativePath::parse(input),
                Err(expected),
                "input: {input:?}"
            );
        }
    }

    /// Table test: the wire bounds are 1020 bytes per segment, 16 KiB per path
    /// and depth 256; exactly-at-bound values pass and one-over values fail.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-003)
    #[test]
    fn enforces_wire_bounds_exactly() {
        let ok_segment = "x".repeat(MAX_SEGMENT_BYTES);
        let parsed = SafeRelativePath::parse(ok_segment.as_bytes()).expect("segment at bound");
        assert_eq!(parsed.as_bytes(), ok_segment.as_bytes());

        let over_segment = "x".repeat(MAX_SEGMENT_BYTES + 1);
        assert_eq!(
            SafeRelativePath::parse(over_segment.as_bytes()),
            Err(SafePathError::TooLong)
        );

        // Total path bound: exactly at the bound passes, one byte over fails.
        // Segments stay short and few so only the total bound is under test.
        let mut at_bound = Vec::new();
        while at_bound.len() < MAX_PATH_BYTES {
            if !at_bound.is_empty() {
                at_bound.push(b'/');
            }
            let take = (MAX_PATH_BYTES - at_bound.len()).min(MAX_SEGMENT_BYTES);
            at_bound.extend(std::iter::repeat_n(b'x', take));
        }
        assert_eq!(at_bound.len(), MAX_PATH_BYTES);
        assert!(SafeRelativePath::parse(&at_bound).is_ok());
        let mut over_bound = at_bound;
        over_bound.extend_from_slice(b"/x");
        assert_eq!(
            SafeRelativePath::parse(&over_bound),
            Err(SafePathError::TooLong)
        );

        let depth_ok = "x/".repeat(MAX_DEPTH);
        let parsed =
            SafeRelativePath::parse(depth_ok.trim_end_matches('/').as_bytes()).expect("depth ok");
        assert_eq!(parsed.segments().count(), MAX_DEPTH);

        let depth_over = "x/".repeat(MAX_DEPTH + 1);
        assert_eq!(
            SafeRelativePath::parse(depth_over.trim_end_matches('/').as_bytes()),
            Err(SafePathError::TooDeep)
        );
    }

    /// Parsing is the identity on success: one wire path is exactly one byte
    /// string, so distinct keys can never alias each other through
    /// normalization.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-001)
    #[test]
    fn parse_is_the_identity_on_success() {
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        for _ in 0..2048 {
            let input = fuzz_bytes(&mut seed, 64);
            if let Ok(parsed) = SafeRelativePath::parse(&input) {
                assert_eq!(parsed.as_bytes(), input.as_slice(), "input: {input:?}");
            }
        }
    }

    /// No accepted path ever contains an empty, `.` or `..` segment, or a NUL
    /// byte.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-001)
    #[test]
    fn accepted_paths_never_contain_dangerous_segments() {
        let mut seed = 0xD1B5_4A32_D192_ED03_u64;
        for _ in 0..2048 {
            let input = fuzz_bytes(&mut seed, 96);
            if let Ok(parsed) = SafeRelativePath::parse(&input) {
                let mut count = 0usize;
                for segment in parsed.segments() {
                    count += 1;
                    assert!(!segment.is_empty(), "input: {input:?}");
                    assert_ne!(segment, b".", "input: {input:?}");
                    assert_ne!(segment, b"..", "input: {input:?}");
                    assert!(!segment.contains(&0), "input: {input:?}");
                }
                assert!(count >= 1, "input: {input:?}");
            }
        }
    }

    /// No combination of hostile segments may ever produce a path that leaves
    /// the root it is joined onto.
    #[test]
    fn hostile_segment_combinations_never_escape_the_root() {
        let segments: [&[u8]; 10] = [
            b"", b".", b"..", b"a", b"C:", b"\\", b"\0", b"//", b"/etc", b"x",
        ];
        let separators: [&[u8]; 3] = [b"/", b"\\", b"//"];
        let mut checked = 0usize;

        for first in segments {
            for second in segments {
                for separator in separators {
                    let mut input = Vec::new();
                    input.extend_from_slice(first);
                    input.extend_from_slice(separator);
                    input.extend_from_slice(second);
                    if let Ok(parsed) = SafeRelativePath::parse(&input) {
                        let normalized = parsed.as_bytes();
                        assert!(!normalized.is_empty(), "input: {input:?}");
                        assert_ne!(normalized[0], b'/', "input: {input:?}");
                        assert_ne!(normalized[normalized.len() - 1], b'/', "input: {input:?}");
                        for segment in parsed.segments() {
                            assert!(!segment.is_empty(), "input: {input:?}");
                            assert_ne!(segment, b".", "input: {input:?}");
                            assert_ne!(segment, b"..", "input: {input:?}");
                            assert!(!segment.contains(&0), "input: {input:?}");
                        }
                    }
                    checked += 1;
                }
            }
        }
        assert_eq!(checked, segments.len() * segments.len() * separators.len());
    }

    /// Non-UTF-8 wire paths carry their raw bytes into the local name on Unix.
    #[cfg(unix)]
    #[test]
    fn to_local_path_is_byte_exact_on_unix() {
        use std::os::unix::ffi::OsStrExt;

        let wire = &[b'a', 0xFF, b'/', b'b', 0x80, b'c'][..];
        let parsed = SafeRelativePath::parse(wire).expect("legal name");
        let local = parsed.to_local_path().expect("representable");
        assert_eq!(local.as_os_str().as_bytes(), wire);
    }

    /// Deterministic pseudo-random bytes for the property-style tests (no
    /// test-only random dependency).
    fn fuzz_bytes(seed: &mut u64, max_len: usize) -> Vec<u8> {
        let mut state = xorshift(seed);
        let len = (state % max_len as u64) as usize;
        (0..len)
            .map(|_| {
                state = xorshift(&mut state);
                (state % 256) as u8
            })
            .collect()
    }

    fn xorshift(state: &mut u64) -> u64 {
        // xorshift64*
        *state ^= *state >> 12;
        *state ^= *state << 25;
        *state ^= *state >> 27;
        state.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}
