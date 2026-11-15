//! Wire-path validation for peer-controlled relative paths.
//!
//! Every path that arrives from a remote peer is attacker-controlled. Before it
//! is materialized under a local mirror root it must be parsed into a
//! [`SafeRelativePath`]; the filesystem operations themselves are bound to
//! directory handles by [`crate::sync::safe_root::SafeRoot`], so no write can
//! leave the root even under symlink races.
//!
//! The wire grammar is TB-DOC-KEY v2 (Story 71): a wire path is a byte string,
//! and everything a given operating system legitimately allows as a file name
//! is legal on the wire — `\`, `:`, control characters, trailing dots or
//! spaces and reserved Windows device names all round-trip. Non-UTF-8 bytes are
//! the one exception: they are rejected, because a name that is not valid UTF-8
//! can only be created on a byte-name filesystem (Linux/Unix) and cannot be
//! carried by the JSON API surface or the text selection file, so accepting it
//! would promise a replication path no client can address.
//! Only cage escapes are forbidden: anything that could make a join leave the
//! mirror root (`..`, absolute paths, empty segments, NUL) plus the wire
//! bounds. Parsing is canonical-only: a non-canonical key is rejected, never
//! normalized, so one wire path maps to exactly one local name.

use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;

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
    /// The wire bytes are not valid UTF-8. Such a name can only be created on a
    /// byte-name filesystem, and no client can address it: the JSON API surface
    /// and the text selection file are both UTF-8. It is refused at the grammar
    /// rather than carried to a layer that would have to drop it later.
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
                "path contains bytes that are not valid UTF-8; such a name can only exist on a byte-name filesystem and cannot be addressed through the UTF-8 API"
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
    /// empty segments, over-limit payloads (see [`MAX_SEGMENT_BYTES`],
    /// [`MAX_PATH_BYTES`], [`MAX_DEPTH`]) and bytes that are not valid UTF-8.
    /// Everything else is legal — in particular `\`, `:`, control characters,
    /// trailing dots or spaces and reserved Windows device names, because any of
    /// those can be a legitimate file name on some operating system and every
    /// one of them survives a UTF-8 round trip.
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
        if std::str::from_utf8(input).is_err() {
            return Err(SafePathError::NonUtf8);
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
    /// The value is always valid UTF-8 (the grammar rejects anything else), so
    /// on Unix the wire bytes are the native name bytes and the reconstruction
    /// is exact. On other platforms this is a conservative stand-in for the
    /// per-OS name policy: only names the platform treats verbatim are
    /// reconstructed (no separator or drive/stream colon, no reserved device
    /// name, no trailing dot or space); anything else is refused with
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

#[cfg(test)]
mod tests {
    use super::{MAX_DEPTH, MAX_PATH_BYTES, MAX_SEGMENT_BYTES, SafePathError, SafeRelativePath};

    /// Table test: names that some operating system legitimately allows are
    /// legal on the wire, byte for byte — as long as they are valid UTF-8.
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
        ] {
            let parsed = SafeRelativePath::parse(input).expect("legal name");
            assert_eq!(parsed.as_bytes(), input, "input: {input:?}");
        }
    }

    /// Non-UTF-8 bytes are refused at the grammar: a name that is not valid
    /// UTF-8 can only exist on a byte-name filesystem, and neither the JSON API
    /// nor the text selection file can carry it, so no client could address the
    /// replicated path.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-002)
    #[test]
    fn rejects_non_utf8_name_bytes() {
        for input in [
            &[0x61, 0xFF, 0x62][..],       // a<FF>b
            &[0x63, 0x61, 0x66, 0xE9][..], // "caf" + Latin-1 é
            &[0x61, 0x2F, 0x80][..],       // a/<80>b
        ] {
            assert_eq!(
                SafeRelativePath::parse(input),
                Err(SafePathError::NonUtf8),
                "input: {input:?}"
            );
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

    /// A wire path reconstructs to the identical local name bytes on Unix,
    /// including multi-byte UTF-8 and names Windows would reinterpret.
    #[cfg(unix)]
    #[test]
    fn to_local_path_is_byte_exact_on_unix() {
        use std::os::unix::ffi::OsStrExt;

        let wire = "caf\u{e9}/a\\\\b/meeting 10:30.txt".as_bytes();
        let parsed = SafeRelativePath::parse(wire).expect("legal name");
        let local = parsed.to_local_path().expect("representable");
        assert_eq!(local.as_os_str().as_bytes(), wire);
    }

    /// Deterministic pseudo-random UTF-8 payloads for the property-style tests
    /// (no test-only random dependency).
    ///
    /// The pool deliberately includes the hostile characters the grammar must
    /// handle — NUL, `/`, `.` — so the tests still exercise rejection paths,
    /// while every generated payload is valid UTF-8, which is what the grammar
    /// accepts.
    fn fuzz_bytes(seed: &mut u64, max_len: usize) -> Vec<u8> {
        const POOL: [&str; 14] = [
            "a", "Z", "9", "/", ".", "\0", "é", "ł", "中", "🙂", "\\", ":", " ", "-",
        ];
        let mut state = xorshift(seed);
        let len = (state % max_len as u64) as usize;
        let mut payload = String::new();
        for _ in 0..len {
            state = xorshift(&mut state);
            payload.push_str(POOL[(state % POOL.len() as u64) as usize]);
        }
        payload.into_bytes()
    }

    fn xorshift(state: &mut u64) -> u64 {
        // xorshift64*
        *state ^= *state >> 12;
        *state ^= *state << 25;
        *state ^= *state >> 27;
        state.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}
