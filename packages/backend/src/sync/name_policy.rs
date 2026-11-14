//! Per-target local name policy for materializing wire paths.
//!
//! Maps source segments the local OS cannot store (`:`, `\`, reserved device
//! names, trailing dots, non-UTF-8) or that would collide on a case- or
//! normalization-insensitive root. Every non-identity mapping is recorded in
//! the name map; the reverse direction is table-driven only.
//!
//! `U+F000` marks aliases and is escaped inside source names (doubled on byte
//! targets; `U+F000..=U+F0FF` block escape on Windows-style targets), so an
//! aliased name can never collide with a real source name. The display form
//! strips the marker.
//!
//! See `specs/sync-reconciliation.md` for the wire-path contract.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// The reserved private-use marker character (alias names, escape introducer).
pub const RESERVED_MARKER_CHAR: char = '\u{F000}';

/// UTF-8 encoding of [`RESERVED_MARKER_CHAR`].
pub const RESERVED_MARKER_BYTES: [u8; 3] = [0xEF, 0x80, 0x80];

/// Escape block base: forbidden characters map to `PUA_BASE + <char>`.
const PUA_BASE: u32 = 0xF000;

/// Escape block upper bound (the reserved marker range).
const PUA_END: u32 = 0xF0FF;

/// Reserved local-only name prefixes: transient files of the materializer
/// (atomic-write temporaries) and name-policy probes. The watcher never
/// publishes them and the name map never maps onto them. A prefix matches a
/// name at any depth.
pub const LOCAL_ONLY_PREFIXES: [&str; 2] = [".bl-tmp-", ".bl71-probe-"];

/// Reserved local-only names at a share root, matched exactly.
///
/// The read-mirror selection file is local policy at the mirror root, exactly
/// as `.kinhiveignore` is at a source root: a write-capable share that carries
/// one must not publish it, while a nested file with the same name is an
/// ordinary file.
pub const LOCAL_ONLY_ROOT_NAMES: [&str; 1] = [".kinhive-select"];

/// Why a wire path maps to a non-identity local name, or why it could not be
/// materialized at all. Serialized as written (`CaseCollision`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "PascalCase")]
pub enum NameMappingReason {
    /// A literal `U+F000..=U+F0FF` character was escaped in the local name.
    ReservedMarker,
    /// A Windows reserved device name (`CON`, `NUL`, `COM1`, ...) was mapped.
    ReservedName,
    /// A character the Windows namespace forbids (`:`, `\`, control, ...) was
    /// mapped.
    ForbiddenChar,
    /// Trailing dots or spaces were mapped.
    TrailingDotOrSpace,
    /// Non-UTF-8 name bytes were mapped to `U+F000 + <byte>`.
    NonUtf8Name,
    /// The local name folds case-insensitively onto an existing sibling.
    CaseCollision,
    /// The local name folds (Unicode normalization) onto an existing sibling.
    NormalizationCollision,
    /// A real source name collides with an existing alias's display name; it
    /// keeps its own local name and the alias keeps its mapping.
    AliasNameCollision,
    /// Materialization was refused: a symlink sits in or at the target path.
    ContainmentRefused,
    /// The name cannot be stored locally even after mapping.
    UnrepresentableName,
}

impl NameMappingReason {
    pub fn as_str(self) -> &'static str {
        match self {
            NameMappingReason::ReservedMarker => "ReservedMarker",
            NameMappingReason::ReservedName => "ReservedName",
            NameMappingReason::ForbiddenChar => "ForbiddenChar",
            NameMappingReason::TrailingDotOrSpace => "TrailingDotOrSpace",
            NameMappingReason::NonUtf8Name => "NonUtf8Name",
            NameMappingReason::CaseCollision => "CaseCollision",
            NameMappingReason::NormalizationCollision => "NormalizationCollision",
            NameMappingReason::AliasNameCollision => "AliasNameCollision",
            NameMappingReason::ContainmentRefused => "ContainmentRefused",
            NameMappingReason::UnrepresentableName => "UnrepresentableName",
        }
    }

    pub fn from_code(value: &str) -> Option<Self> {
        match value {
            "ReservedMarker" => Some(NameMappingReason::ReservedMarker),
            "ReservedName" => Some(NameMappingReason::ReservedName),
            "ForbiddenChar" => Some(NameMappingReason::ForbiddenChar),
            "TrailingDotOrSpace" => Some(NameMappingReason::TrailingDotOrSpace),
            "NonUtf8Name" => Some(NameMappingReason::NonUtf8Name),
            "CaseCollision" => Some(NameMappingReason::CaseCollision),
            "NormalizationCollision" => Some(NameMappingReason::NormalizationCollision),
            "AliasNameCollision" => Some(NameMappingReason::AliasNameCollision),
            "ContainmentRefused" => Some(NameMappingReason::ContainmentRefused),
            "UnrepresentableName" => Some(NameMappingReason::UnrepresentableName),
            _ => None,
        }
    }
}

/// Whose name rules apply at materialization time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameTarget {
    /// The local OS stores any name bytes verbatim (Linux, macOS).
    Posix,
    /// The local OS restricts the name namespace (Windows): forbidden
    /// characters, reserved device names, trailing dots/spaces and non-UTF-8
    /// bytes are mapped into the PUA escape block.
    Windows,
}

/// Filesystem-level name semantics of the target root, probed at run time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FsCapabilities {
    pub case_insensitive: bool,
    pub normalization_insensitive: bool,
}

impl FsCapabilities {
    /// Probe the real name semantics of `dir` with transient files.
    ///
    /// The probe file names carry the reserved local-only prefix, so a
    /// watcher over the same root never publishes them.
    pub fn probe(dir: &Path) -> std::io::Result<Self> {
        let id = probe_id();
        let lower = dir.join(format!(".bl71-probe-{id}-a"));
        let upper = dir.join(format!(".BL71-PROBE-{id}-A"));

        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lower)?;
        let case_insensitive = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&upper)
        {
            // Both names exist side by side: the root tells them apart.
            Ok(_) => {
                let _ = std::fs::remove_file(&upper);
                false
            }
            // The upper-cased name folded onto the lower-cased one.
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => true,
            Err(err) => {
                let _ = std::fs::remove_file(&lower);
                return Err(err);
            }
        };
        let _ = std::fs::remove_file(&lower);

        let mut normalization_insensitive = false;
        let nfc = format!(".bl71-probe-{id}-caf\u{e9}");
        let nfd = format!(".bl71-probe-{id}-cafe\u{301}");
        if nfc != nfd {
            let nfc_path = dir.join(&nfc);
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&nfc_path)?;
            normalization_insensitive = match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(dir.join(&nfd))
            {
                // Both forms exist side by side: the root does not normalize.
                Ok(_) => {
                    let _ = std::fs::remove_file(dir.join(&nfd));
                    false
                }
                // The NFD form folded onto the NFC one.
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => true,
                Err(err) => {
                    let _ = std::fs::remove_file(&nfc_path);
                    return Err(err);
                }
            };
            let _ = std::fs::remove_file(&nfc_path);
        }

        Ok(Self {
            case_insensitive,
            normalization_insensitive,
        })
    }

    /// Probe once per canonical root per process.
    pub fn probe_cached(dir: &Path) -> Self {
        static CACHE: OnceLock<Mutex<HashMap<PathBuf, FsCapabilities>>> = OnceLock::new();
        let key = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        if let Some(hit) = CACHE
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .ok()
            .and_then(|cache| cache.get(&key).copied())
        {
            return hit;
        }
        let caps = Self::probe(&key).unwrap_or_default();
        if let Ok(mut cache) = CACHE.get_or_init(|| Mutex::new(HashMap::new())).lock() {
            cache.insert(key, caps);
        }
        caps
    }
}

fn probe_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64 ^ d.as_secs())
        .unwrap_or(0);
    format!("{:x}-{:x}", std::process::id(), nanos)
}

/// One mapped segment plus the reasons the mapping is not the identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappedSegment {
    pub name: Vec<u8>,
    pub reasons: Vec<NameMappingReason>,
}

impl MappedSegment {
    fn identity(name: Vec<u8>) -> Self {
        Self {
            name,
            reasons: Vec::new(),
        }
    }

    pub fn is_identity(&self) -> bool {
        self.reasons.is_empty()
    }
}

/// The per-root local name policy: target name rules plus probed root
/// capabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalNamePolicy {
    pub target: NameTarget,
    pub caps: FsCapabilities,
}

impl LocalNamePolicy {
    /// Detect the policy for a mirror root: probed capabilities plus the name
    /// rules of the current OS.
    pub fn detect(root: &Path) -> Self {
        Self {
            target: Self::default_target(),
            caps: FsCapabilities::probe_cached(root),
        }
    }

    pub fn for_target(target: NameTarget, caps: FsCapabilities) -> Self {
        Self { target, caps }
    }

    pub fn default_target() -> NameTarget {
        if cfg!(windows) {
            NameTarget::Windows
        } else {
            NameTarget::Posix
        }
    }

    /// Map one wire segment to its local name. The mapping is injective and
    /// reversible through the name map; identity mappings carry no reason.
    pub fn map_segment(&self, wire: &[u8]) -> MappedSegment {
        match self.target {
            NameTarget::Posix => map_segment_posix(wire),
            NameTarget::Windows => map_segment_windows(wire),
        }
    }

    /// Fold a local name for collision detection: case folding and/or Unicode
    /// normalization, only as far as the root is insensitive to it.
    pub fn fold(&self, name: &[u8]) -> Vec<u8> {
        use unicode_normalization::UnicodeNormalization;
        let text = String::from_utf8_lossy(name);
        let mut out = if self.caps.case_insensitive {
            text.to_lowercase()
        } else {
            text.into_owned()
        };
        if self.caps.normalization_insensitive {
            out = out.nfc().collect();
        }
        out.into_bytes()
    }

    /// The reason two distinct names collide under [`LocalNamePolicy::fold`],
    /// if they do.
    pub fn collision_reason(&self, a: &[u8], b: &[u8]) -> Option<NameMappingReason> {
        if a == b || self.fold(a) != self.fold(b) {
            return None;
        }
        let (left, right) = (
            String::from_utf8_lossy(a).to_lowercase(),
            String::from_utf8_lossy(b).to_lowercase(),
        );
        if self.caps.case_insensitive && left == right {
            Some(NameMappingReason::CaseCollision)
        } else {
            Some(NameMappingReason::NormalizationCollision)
        }
    }

    /// The collision alias for a mapped segment: `<stem><marker> (case
    /// conflict N)<ext>`, whose display form is `<stem> (case conflict N)<ext>`.
    pub fn alias_segment(&self, mapped: &[u8], n: u32) -> Vec<u8> {
        let (stem, ext) = split_stem_ext(mapped);
        let mut out = Vec::with_capacity(mapped.len() + 24);
        out.extend_from_slice(stem);
        out.extend_from_slice(&RESERVED_MARKER_BYTES);
        out.extend_from_slice(format!(" (case conflict {n})").as_bytes());
        out.extend_from_slice(ext);
        out
    }

    /// Split a local name into the wire segments it stands for — the identity
    /// on POSIX, the reverse of the PUA mapping on Windows-style targets is
    /// table-driven and never guessed here.
    pub fn display_local(name: &[u8]) -> String {
        String::from_utf8_lossy(&strip_alias_markers(name)).into_owned()
    }
}

/// Split a name into stem and extension at the last dot; a leading dot (or no
/// dot at all) leaves the whole name as the stem.
fn split_stem_ext(name: &[u8]) -> (&[u8], &[u8]) {
    match name.iter().rposition(|b| *b == b'.') {
        Some(pos) if pos > 0 => name.split_at(pos),
        _ => (name, &[]),
    }
}

/// Drop the single marker an alias name embeds; halve the doubled markers of
/// escaped literal markers so the display form shows the real characters.
pub fn strip_alias_markers(name: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(name.len());
    let mut idx = 0;
    while idx < name.len() {
        if name[idx..].starts_with(&RESERVED_MARKER_BYTES) {
            let mut run = 0;
            while name[idx..].starts_with(&RESERVED_MARKER_BYTES) {
                run += 1;
                idx += RESERVED_MARKER_BYTES.len();
            }
            for _ in 0..run / 2 {
                out.extend_from_slice(&RESERVED_MARKER_BYTES);
            }
        } else {
            out.push(name[idx]);
            idx += 1;
        }
    }
    out
}

/// True when a name is one of the reserved local-only transient names.
pub fn is_local_only_name(name: &[u8]) -> bool {
    LOCAL_ONLY_PREFIXES
        .iter()
        .any(|prefix| name.starts_with(prefix.as_bytes()))
}

/// True when a share-relative wire path is a reserved local-only name at the
/// share root. A nested file with the same name is an ordinary file.
pub fn is_local_only_root_path(rel_path: &str) -> bool {
    LOCAL_ONLY_ROOT_NAMES.contains(&rel_path)
}

/// POSIX targets store name bytes verbatim; only the reserved marker is
/// escaped (doubled) so alias names stay unclaimable by construction.
fn map_segment_posix(wire: &[u8]) -> MappedSegment {
    if !contains_marker(wire) {
        return MappedSegment::identity(wire.to_vec());
    }
    let mut name = Vec::with_capacity(wire.len() + RESERVED_MARKER_BYTES.len());
    let mut idx = 0;
    while idx < wire.len() {
        if wire[idx..].starts_with(&RESERVED_MARKER_BYTES) {
            name.extend_from_slice(&RESERVED_MARKER_BYTES);
            name.extend_from_slice(&RESERVED_MARKER_BYTES);
            idx += RESERVED_MARKER_BYTES.len();
        } else {
            name.push(wire[idx]);
            idx += 1;
        }
    }
    MappedSegment {
        name,
        reasons: vec![NameMappingReason::ReservedMarker],
    }
}

fn contains_marker(name: &[u8]) -> bool {
    name.windows(RESERVED_MARKER_BYTES.len())
        .any(|w| w == RESERVED_MARKER_BYTES)
}

/// Windows-style targets: forbidden characters, reserved device names,
/// trailing dots/spaces and non-UTF-8 bytes map into the PUA escape block.
/// Literal escape-block characters are prefixed with the marker so the whole
/// mapping stays injective.
fn map_segment_windows(wire: &[u8]) -> MappedSegment {
    // (char, already mapped from a non-UTF-8 byte) pairs: escaped bytes land
    // in the PUA block directly and must not be re-escaped.
    let mut chars: Vec<(char, bool)> = Vec::with_capacity(wire.len());
    let mut reasons: Vec<NameMappingReason> = Vec::new();
    let mut idx = 0;
    while idx < wire.len() {
        match std::str::from_utf8(&wire[idx..]) {
            Ok(text) => {
                chars.extend(text.chars().map(|ch| (ch, false)));
                idx = wire.len();
            }
            Err(err) => {
                let valid = err.valid_up_to();
                chars.extend(
                    std::str::from_utf8(&wire[idx..idx + valid])
                        .unwrap()
                        .chars()
                        .map(|ch| (ch, false)),
                );
                idx += valid.max(1);
                if valid == 0 {
                    let escaped = char::from_u32(PUA_BASE + wire[idx - 1] as u32).unwrap();
                    chars.push((escaped, true));
                    push_unique(&mut reasons, NameMappingReason::NonUtf8Name);
                }
            }
        }
    }

    let mut mapped: Vec<char> = Vec::with_capacity(chars.len());
    for (ch, already_mapped) in chars.iter().copied() {
        if already_mapped {
            mapped.push(ch);
        } else if is_forbidden_windows(ch) {
            mapped.push(char::from_u32(PUA_BASE + ch as u32).unwrap());
            push_unique(&mut reasons, NameMappingReason::ForbiddenChar);
        } else if (PUA_BASE..=PUA_END).contains(&(ch as u32)) {
            mapped.push(RESERVED_MARKER_CHAR);
            mapped.push(ch);
            push_unique(&mut reasons, NameMappingReason::ReservedMarker);
        } else {
            mapped.push(ch);
        }
    }

    let mut trailing: Vec<char> = Vec::new();
    while matches!(mapped.last(), Some('.' | ' ')) {
        trailing.push(mapped.pop().unwrap());
    }
    for ch in trailing.iter().rev() {
        mapped.push(char::from_u32(PUA_BASE + *ch as u32).unwrap());
        push_unique(&mut reasons, NameMappingReason::TrailingDotOrSpace);
    }

    if is_reserved_device_name(&chars.iter().map(|(ch, _)| *ch).collect::<Vec<_>>()) {
        if let Some(first) = mapped.first_mut() {
            *first = char::from_u32(PUA_BASE + *first as u32).unwrap();
        }
        push_unique(&mut reasons, NameMappingReason::ReservedName);
    }

    let name: Vec<u8> = mapped.iter().collect::<String>().into_bytes();
    if reasons.is_empty() {
        MappedSegment::identity(name)
    } else {
        MappedSegment { name, reasons }
    }
}

fn push_unique(reasons: &mut Vec<NameMappingReason>, reason: NameMappingReason) {
    if !reasons.contains(&reason) {
        reasons.push(reason);
    }
}

fn is_forbidden_windows(ch: char) -> bool {
    matches!(ch, '<' | '>' | ':' | '"' | '\\' | '|' | '?' | '*') || (ch as u32) < 0x20 && ch != '\0'
}

fn is_reserved_device_name(chars: &[char]) -> bool {
    let base: String = chars
        .iter()
        .take_while(|c| **c != '.')
        .collect::<String>()
        .to_ascii_uppercase();
    const RESERVED: [&str; 25] = [
        "CON", "PRN", "AUX", "NUL", "CLOCK$", "CONIN$", "CONOUT$", "COM1", "COM2", "COM3", "COM4",
        "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6",
        "LPT7", "LPT8", "LPT9",
    ];
    RESERVED.contains(&base.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn posix() -> LocalNamePolicy {
        LocalNamePolicy::for_target(NameTarget::Posix, FsCapabilities::default())
    }

    fn windows() -> LocalNamePolicy {
        LocalNamePolicy::for_target(NameTarget::Windows, FsCapabilities::default())
    }

    fn case_insensitive() -> LocalNamePolicy {
        LocalNamePolicy::for_target(
            NameTarget::Posix,
            FsCapabilities {
                case_insensitive: true,
                normalization_insensitive: false,
            },
        )
    }

    /// The read-mirror selection file is a reserved local-only name at the
    /// share root only: a write share that carries one does not publish it,
    /// while a nested file with the same name is an ordinary file.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-012)
    #[test]
    fn the_selection_file_is_reserved_at_the_root_only() {
        assert!(is_local_only_root_path(".kinhive-select"));
        assert!(!is_local_only_root_path("sub/.kinhive-select"));
        assert!(!is_local_only_root_path(".kinhive-select.bak"));
        assert!(!is_local_only_root_path("notes.txt"));
        assert!(
            !is_local_only_name(b".kinhive-select"),
            "the exact-name reservation is separate from the transient prefixes"
        );
    }

    /// POSIX mapping is the identity on every legitimate name; only the
    /// reserved marker escapes.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-009)
    #[test]
    fn posix_mapping_is_verbatim_except_reserved_marker() {
        for wire in [
            &b"meeting 10:30.txt"[..],
            &b"a\\b"[..],
            &b"CON"[..],
            &b"a."[..],
            "caf\u{e9}.txt".as_bytes(),
            &[0x61, 0xFF, 0x62][..],
        ] {
            let mapped = posix().map_segment(wire);
            assert!(mapped.is_identity(), "wire: {wire:?}");
            assert_eq!(mapped.name, wire);
        }

        let marked = posix().map_segment("a\u{F000}b".as_bytes());
        assert_eq!(
            marked.reasons,
            vec![NameMappingReason::ReservedMarker],
            "the reserved marker is escaped in turn"
        );
        assert_eq!(
            marked.name,
            "a\u{F000}\u{F000}b".as_bytes(),
            "doubled marker keeps the mapping injective"
        );
    }

    /// The Windows mapping table is reversible and injective; a source name
    /// that contains the reserved marker itself can never collide with a
    /// mapped form.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-009)
    #[test]
    fn windows_mapping_is_reversible_and_injective() {
        let colon = windows().map_segment(b"a:b");
        assert_eq!(colon.name, "a\u{F03A}b".as_bytes());
        assert_eq!(colon.reasons, vec![NameMappingReason::ForbiddenChar]);

        let backslash = windows().map_segment(b"a\\b");
        assert_eq!(backslash.name, "a\u{F05C}b".as_bytes());

        let con = windows().map_segment(b"CON");
        assert_eq!(con.name, "\u{F043}ON".as_bytes());
        assert_eq!(con.reasons, vec![NameMappingReason::ReservedName]);

        let con_txt = windows().map_segment(b"CON.txt");
        assert_eq!(con_txt.name, "\u{F043}ON.txt".as_bytes());

        let trailing = windows().map_segment(b"notes. ");
        assert_eq!(trailing.name, "notes\u{F02E}\u{F020}".as_bytes());
        assert_eq!(
            trailing.reasons,
            vec![NameMappingReason::TrailingDotOrSpace]
        );

        let invalid = windows().map_segment(&[0x61, 0xFF, 0x62]);
        assert_eq!(invalid.name, "a\u{F0FF}b".as_bytes());
        assert_eq!(invalid.reasons, vec![NameMappingReason::NonUtf8Name]);

        // A literal escape-block character is prefixed with the marker, so it
        // cannot collide with a mapped forbidden character.
        let literal = windows().map_segment("a\u{F03A}b".as_bytes());
        assert_eq!(literal.name, "a\u{F000}\u{F03A}b".as_bytes());
        assert_eq!(literal.reasons, vec![NameMappingReason::ReservedMarker]);
        assert_ne!(literal.name, colon.name);
    }

    /// An alias's display form is `<stem> (case conflict N)<ext>` and no real
    /// source name can ever produce the alias's on-disk name (AC 10: the
    /// marker is escaped in turn, the mapping stays injective).
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-008)
    #[test]
    fn alias_names_cannot_be_claimed_by_source_names() {
        let policy = posix();
        let mapped = policy.map_segment(b"a.txt");
        let alias = policy.alias_segment(&mapped.name, 1);
        assert_eq!(
            LocalNamePolicy::display_local(&alias),
            "a (case conflict 1).txt",
            "the display form is the story's alias spelling"
        );
        assert!(
            alias
                .windows(RESERVED_MARKER_BYTES.len())
                .filter(|w| *w == RESERVED_MARKER_BYTES)
                .count()
                % 2
                == 1,
            "the alias embeds a single bare marker"
        );

        // The real source name that matches the alias display form maps to a
        // different local name than the alias itself.
        let real = policy.map_segment("a (case conflict 1).txt".as_bytes());
        assert_ne!(real.name, alias);

        // A source name that contains the marker itself maps to a name whose
        // marker runs are even, so it cannot equal any alias name either.
        let crafted = policy.map_segment("a\u{F000} (case conflict 1).txt".as_bytes());
        assert_ne!(crafted.name, alias);
        assert_eq!(
            LocalNamePolicy::display_local(&crafted.name),
            "a\u{F000} (case conflict 1).txt",
            "escaped literal markers still display as themselves"
        );

        // Distinct wire names map to distinct local names within one target,
        // and no source name's local form equals an alias form.
        let wires: [&[u8]; 6] = [
            &b"a.txt"[..],
            &b"a.txt "[..],
            &b"A.txt"[..],
            "a\u{F000}b.txt".as_bytes(),
            "a\u{F000}\u{F000}b.txt".as_bytes(),
            &b"a:txt"[..],
        ];
        for target in [policy, windows()] {
            let names: Vec<Vec<u8>> = wires
                .iter()
                .map(|wire| target.map_segment(wire).name)
                .collect();
            let mut seen: std::collections::HashSet<Vec<u8>> = std::collections::HashSet::new();
            for (wire, name) in wires.iter().zip(&names) {
                assert!(seen.insert(name.clone()), "collision for {wire:?}");
            }
            for name in &names {
                for n in 1..=2 {
                    assert!(
                        !seen.contains(&target.alias_segment(name, n)),
                        "alias of {name:?} is claimable by a source name"
                    );
                }
            }
        }
    }

    /// Collision detection folds case only where the root is
    /// case-insensitive, and normalization only where the root folds it.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-010)
    #[test]
    fn collision_detection_respects_root_capabilities() {
        let folded = case_insensitive();
        assert_eq!(
            folded.collision_reason(b"A.txt", b"a.txt"),
            Some(NameMappingReason::CaseCollision)
        );
        assert_eq!(folded.collision_reason(b"a.txt", b"b.txt"), None);
        assert_eq!(posix().collision_reason(b"A.txt", b"a.txt"), None);

        let normalized = LocalNamePolicy::for_target(
            NameTarget::Posix,
            FsCapabilities {
                case_insensitive: false,
                normalization_insensitive: true,
            },
        );
        assert_eq!(
            normalized.collision_reason("caf\u{e9}.txt".as_bytes(), "cafe\u{301}.txt".as_bytes()),
            Some(NameMappingReason::NormalizationCollision)
        );
        assert_eq!(
            posix().collision_reason("caf\u{e9}.txt".as_bytes(), "cafe\u{301}.txt".as_bytes()),
            None
        );
    }

    /// The reason codes round-trip through their stable string form.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-011)
    #[test]
    fn reason_codes_are_stable() {
        assert_eq!(NameMappingReason::CaseCollision.as_str(), "CaseCollision");
        assert_eq!(
            NameMappingReason::from_code("AliasNameCollision"),
            Some(NameMappingReason::AliasNameCollision)
        );
        assert_eq!(NameMappingReason::from_code("nope"), None);
    }

    /// Whether `dir` folds `second` onto `first`: `true` when creating the
    /// second spelling reports the name already exists. `create_new` is what
    /// makes a fold observable — a plain write would open the existing file
    /// on a folding root and report success.
    fn folds_onto(dir: &Path, first: &str, second: &str) -> bool {
        use std::io::ErrorKind;

        let first_path = dir.join(first);
        let second_path = dir.join(second);
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&first_path)
            .expect("create the first spelling");
        let folded = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&second_path)
        {
            Ok(_) => {
                std::fs::remove_file(&second_path).expect("remove the second spelling");
                false
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => true,
            Err(err) => panic!("unexpected error creating the second spelling: {err}"),
        };
        std::fs::remove_file(&first_path).expect("remove the first spelling");
        folded
    }

    /// The probe reads the root's real case semantics: a root that stores both
    /// spellings side by side is case-SENSITIVE, and one that folds them is
    /// insensitive. The expected answer is measured on the same root first, so
    /// the test holds on a case-insensitive CI filesystem as well as a
    /// case-sensitive one.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-010)
    #[test]
    fn probe_reports_the_roots_real_case_semantics() {
        let dir = tempfile::tempdir().expect("tempdir");

        // The pair differs in case alone, so a fold here is a case fold.
        let case_folds = folds_onto(dir.path(), "sensitivity-lower", "SENSITIVITY-LOWER");

        let caps = FsCapabilities::probe(dir.path()).expect("probe");
        assert_eq!(
            caps.case_insensitive,
            case_folds,
            "a root that {} both case spellings must report case_insensitive={}",
            if case_folds { "folds" } else { "holds" },
            case_folds
        );

        // The probe leaves nothing behind: a stray probe file would be
        // published by a watcher over this root.
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .expect("read_dir")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".bl71-probe-") || name.starts_with(".BL71-PROBE-"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "probe files left behind: {leftovers:?}"
        );
    }

    /// The probe reads the root's real normalization semantics: a root that
    /// stores the NFC and NFD forms side by side does not normalize, and one
    /// that folds them is normalization-insensitive. The expected answer is
    /// measured on the same root first, so the test holds on a root that
    /// normalizes as well as on a normalization-sensitive ext4.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-010)
    #[test]
    fn probe_reports_the_roots_real_normalization_semantics() {
        let dir = tempfile::tempdir().expect("tempdir");

        // The pair differs in normalization alone: `é` composed against `e`
        // plus a combining acute.
        let normalization_folds = folds_onto(
            dir.path(),
            "normalization-caf\u{e9}",
            "normalization-cafe\u{301}",
        );

        let caps = FsCapabilities::probe(dir.path()).expect("probe");
        assert_eq!(
            caps.normalization_insensitive,
            normalization_folds,
            "a root that {} both normalization forms must report normalization_insensitive={}",
            if normalization_folds {
                "folds"
            } else {
                "holds"
            },
            normalization_folds
        );

        // The probe leaves nothing behind: a stray probe file would be
        // published by a watcher over this root.
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .expect("read_dir")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".bl71-probe-") || name.starts_with(".BL71-PROBE-"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "probe files left behind: {leftovers:?}"
        );
    }
}
