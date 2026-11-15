//! Lossless local-name ⇄ wire-path encoding (TB-DOC-KEY v2 producer side).
//!
//! A wire path is what a producer puts after `file:` in a document key. Name
//! bytes are carried verbatim — no backslash rewriting, no U+FFFD
//! substitution, no Unicode normalization — so distinct local names always
//! produce distinct keys, and each key parses back to exactly the name it came
//! from ([`SafeRelativePath::parse`] is the identity on success).
//!
//! Names that are not valid UTF-8 are the one exception: they are not
//! publishable at all, because the JSON API surface and the text selection file
//! are UTF-8 and no client could address the replicated path.

use std::path::Path;

use crate::sync::safe_path::SafeRelativePath;

/// Encode a local path (relative to a share root) as its canonical wire path.
///
/// Every component's name bytes are carried verbatim via
/// [`std::ffi::OsStr::as_encoded_bytes`]: raw bytes on Unix, WTF-8 on Windows.
///
/// Returns `None` when the input contains a component the wire grammar
/// forbids (an empty or absolute path, a `.` or `..` component, NUL, a name that
/// is not valid UTF-8) or a name over the wire bounds.
pub fn wire_path_from_local(relative: &Path) -> Option<SafeRelativePath> {
    let mut wire: Vec<u8> = Vec::new();
    for component in relative.iter() {
        let name = component.as_encoded_bytes();
        if name.is_empty() {
            return None;
        }
        if !wire.is_empty() {
            wire.push(b'/');
        }
        wire.extend_from_slice(name);
    }
    SafeRelativePath::parse(&wire).ok()
}

/// Encode `full_path` under `root` as a wire path. Returns `None` when
/// `full_path` is not below `root` or is `root` itself.
pub fn wire_path_under_root(full_path: &Path, root: &Path) -> Option<SafeRelativePath> {
    let relative = full_path.strip_prefix(root).ok()?;
    wire_path_from_local(relative)
}

/// Encode a local relative path as a wire path string for String-keyed
/// bookkeeping (mirror state, watcher file states).
///
/// The grammar accepts only valid UTF-8, so this is exact for every path it
/// returns; a `None` means the path is not publishable at all.
pub fn wire_path_string_from_local(relative: &Path) -> Option<String> {
    let wire = wire_path_from_local(relative)?;
    Some(
        String::from_utf8(wire.as_bytes().to_vec())
            .expect("the wire grammar accepts only valid UTF-8"),
    )
}

/// Whether a raw document key is a `file:` key whose payload the canonical
/// grammar rejects.
///
/// Startup audit (Story 71): such keys are counted and logged per share, then
/// recorded as conflicts on the next sync — never deleted, and previously
/// replicated files stay in place.
pub fn is_rejected_wire_key(key: &[u8]) -> bool {
    crate::doc_keys::file_key_payload(key)
        .is_some_and(|payload| SafeRelativePath::parse(payload).is_err())
}

#[cfg(all(test, unix))]
mod tests {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    use std::path::PathBuf;

    use super::{
        is_rejected_wire_key, wire_path_from_local, wire_path_string_from_local,
        wire_path_under_root,
    };
    use crate::doc_keys::file_key_bytes;
    use crate::sync::safe_path::SafeRelativePath;

    fn os_name(bytes: &[u8]) -> OsString {
        OsString::from_vec(bytes.to_vec())
    }

    fn path_of(names: &[&[u8]]) -> PathBuf {
        let mut path = PathBuf::new();
        for name in names {
            path.push(os_name(name));
        }
        path
    }

    /// Property test: for arbitrary UTF-8 name bytes, the local path round-trips
    /// through the wire form back to the identical name bytes.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-004)
    #[test]
    fn wire_path_round_trips_arbitrary_byte_names() {
        use std::os::unix::ffi::OsStrExt;

        let mut seed = 0xA076_1D64_78BD_642F_u64;
        for _ in 0..512 {
            let depth = 1 + (seed % 4) as usize;
            let names: Vec<Vec<u8>> = (0..depth).map(|_| fuzz_utf8_name(&mut seed, 32)).collect();
            let name_refs: Vec<&[u8]> = names.iter().map(Vec::as_slice).collect();
            let local = path_of(&name_refs);

            let wire = wire_path_from_local(&local).expect("legal name");
            let round_tripped = wire.to_local_path().expect("representable");
            assert_eq!(round_tripped, local, "names: {names:?}");
            assert_eq!(
                round_tripped.as_os_str().as_bytes(),
                local.as_os_str().as_bytes(),
                "names: {names:?}"
            );
            // And the key payload re-parses to the identity.
            let reparsed = SafeRelativePath::parse(wire.as_bytes()).expect("valid wire path");
            assert_eq!(reparsed.as_bytes(), wire.as_bytes());
        }
    }

    /// Distinct local names produce distinct wire paths; the producer never
    /// rewrites or substitutes name bytes.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-004)
    #[test]
    fn producer_carries_name_bytes_verbatim() {
        // `a\b` and `a/b` are different names and must stay different keys.
        let backslash = path_of(&[b"a\\b"]);
        let nested = path_of(&[b"a", b"b"]);
        let backslash_wire = wire_path_from_local(&backslash).expect("legal name");
        let nested_wire = wire_path_from_local(&nested).expect("legal name");
        assert_eq!(backslash_wire.as_bytes(), b"a\\b");
        assert_eq!(nested_wire.as_bytes(), b"a/b");
        assert_ne!(backslash_wire, nested_wire);

        // A colon name emits its colon verbatim (`meeting 10:30.txt`).
        let colon = path_of(&[b"meeting 10:30.txt"]);
        assert_eq!(
            wire_path_from_local(&colon).expect("legal name").as_bytes(),
            b"meeting 10:30.txt"
        );

        // NFC and NFD siblings stay distinct: no Unicode normalization.
        let nfc = path_of(&[b"caf\xC3\xA9.txt"]);
        let nfd = path_of(&[b"cafe\xCC\x81.txt"]);
        assert_ne!(
            wire_path_from_local(&nfc).expect("legal name"),
            wire_path_from_local(&nfd).expect("legal name")
        );
    }

    /// A tree with hostile-looking but legal names emits keys that all pass
    /// `parse` and are pairwise distinct: `a\b`, `a:b`, a multi-byte UTF-8 name,
    /// NFD and NFC siblings, and a nested directory.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-004)
    #[test]
    fn tree_emits_distinct_parseable_keys() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path();
        let names: [&[u8]; 6] = [
            b"a\\b",
            b"a:b",
            "żółć-🙂.txt".as_bytes(),
            b"caf\xC3\xA9.txt",  // NFC
            b"cafe\xCC\x81.txt", // NFD
            b"nested",
        ];
        for name in names {
            let path = root.join(os_name(name));
            if name == b"nested".as_slice() {
                std::fs::create_dir_all(path.join("deep")).expect("mkdir");
                std::fs::write(path.join("deep").join("file.txt"), b"x").expect("write");
            } else {
                std::fs::write(path, name).expect("write");
            }
        }

        let mut keys = Vec::new();
        for entry in walkdir::WalkDir::new(root).follow_links(false) {
            let entry = entry.expect("walkdir entry");
            if entry.path() == root {
                continue;
            }
            let wire = wire_path_under_root(entry.path(), root).expect("under root");
            let reparsed = SafeRelativePath::parse(wire.as_bytes()).expect("valid wire path");
            assert_eq!(reparsed.as_bytes(), wire.as_bytes());
            keys.push(wire);
        }

        keys.sort();
        let total = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), total, "wire paths must be pairwise distinct");
        // 5 files + `nested` + `nested/deep` + `nested/deep/file.txt`.
        assert_eq!(total, 8);
    }

    /// Paths outside the root have no wire form.
    #[test]
    fn rejects_paths_outside_the_root() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path().join("root");
        std::fs::create_dir(&root).expect("mkdir");
        let outside = temp.path().join("outside.txt");
        assert!(wire_path_under_root(&outside, &root).is_none());
    }

    /// The String-keyed adapter is exact for UTF-8 names and refuses a name
    /// that is not valid UTF-8 instead of collapsing it with U+FFFD.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-004)
    #[test]
    fn string_adapter_never_substitutes_bytes() {
        let utf8 = path_of(&[b"meeting 10:30.txt", b"a\\b"]);
        assert_eq!(
            wire_path_string_from_local(&utf8).as_deref(),
            Some("meeting 10:30.txt/a\\b")
        );

        let non_utf8 = path_of(&[&[0x66, 0x6F, 0x6F, 0xFF, 0x62, 0x61, 0x72]]);
        assert_eq!(wire_path_string_from_local(&non_utf8), None);
    }

    /// The startup audit counts exactly the `file:` keys the canonical grammar
    /// rejects, and nothing else — including a non-UTF-8 payload, which the
    /// grammar now rejects like any other non-canonical key.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-001)
    #[test]
    fn startup_audit_counts_only_rejected_file_keys() {
        assert!(is_rejected_wire_key(&file_key_bytes(b"a//b")));
        assert!(is_rejected_wire_key(&file_key_bytes(b"../x")));
        assert!(is_rejected_wire_key(&file_key_bytes(b"a\0b")));
        assert!(is_rejected_wire_key(&file_key_bytes(b"")));
        assert!(is_rejected_wire_key(&file_key_bytes(&[0x66, 0xFF])));
        assert!(!is_rejected_wire_key(&file_key_bytes(b"meeting 10:30.txt")));
        assert!(!is_rejected_wire_key(b"meta:file:a//b"));
        assert!(!is_rejected_wire_key(b"meta:name"));
    }

    /// Deterministic pseudo-random UTF-8 name bytes for the round-trip property
    /// (no test-only random dependency). Excludes NUL, `/` and `.`, none of
    /// which can be a local name component, and draws from a character pool that
    /// keeps the names valid UTF-8 while still covering multi-byte sequences.
    fn fuzz_utf8_name(seed: &mut u64, max_len: usize) -> Vec<u8> {
        const POOL: [&str; 11] = ["a", "Z", "0", "é", "ü", "ł", "中", "🙂", "\\", ":", " "];
        let mut state = xorshift(seed);
        let len = 1 + (state % max_len as u64) as usize;
        let mut name = String::new();
        for _ in 0..len {
            state = xorshift(&mut state);
            name.push_str(POOL[(state % POOL.len() as u64) as usize]);
        }
        name.into_bytes()
    }

    fn xorshift(state: &mut u64) -> u64 {
        // xorshift64*
        *state ^= *state >> 12;
        *state ^= *state << 25;
        *state ^= *state >> 27;
        state.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}
