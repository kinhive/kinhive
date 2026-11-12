//! The name map: reversible wire-path ↔ local-path mappings (Story 71).
//!
//! Every non-identity materialization and every entry the filesystem refused
//! is recorded as a [`CompatEntry`] — one row in the per-share name map,
//! listed by `GET /api/shares/{id}/compat`. [`NameMapIndex`] resolves wire
//! paths to local names through those rows (existing rows win, so a mapping
//! is stable across syncs) and reverse-maps local paths back to their wire
//! form for the watcher, so a local edit of an alias is emitted under its
//! original key and aliases never echo back as new keys.

use std::collections::HashMap;

use crate::sync::safe_path::SafeRelativePath;
use crate::sync::safe_root::{ContainmentError, LocalRelPath};

use super::name_policy::{LocalNamePolicy, MappedSegment, NameMappingReason};

/// One row of the per-share name map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatEntry {
    /// Canonical TB-DOC-KEY v2 wire path payload.
    pub wire_path: Vec<u8>,
    /// The on-disk name the wire path materialized under; `None` records an
    /// entry that could not be materialized at all.
    pub local_path: Option<Vec<u8>>,
    pub reason: NameMappingReason,
}

impl CompatEntry {
    /// The human-facing wire form (non-UTF-8 bytes display lossily).
    pub fn wire_display(&self) -> String {
        String::from_utf8_lossy(&self.wire_path).into_owned()
    }

    /// The human-facing local form; the reserved alias marker is stripped.
    pub fn local_display(&self) -> Option<String> {
        self.local_path
            .as_deref()
            .map(LocalNamePolicy::display_local)
    }
}

/// In-memory index over the name-map rows of one share.
#[derive(Debug, Default, Clone)]
pub struct NameMapIndex {
    by_wire: HashMap<Vec<u8>, Vec<u8>>,
    by_local: HashMap<Vec<u8>, Vec<u8>>,
}

impl NameMapIndex {
    pub fn from_rows(rows: impl IntoIterator<Item = CompatEntry>) -> Self {
        let mut index = Self::default();
        for row in rows {
            index.insert(&row);
        }
        index
    }

    /// Claim the entry's local name for its wire path. Not-materialized rows
    /// claim nothing: the same wire path is retried on the next sync.
    pub fn insert(&mut self, entry: &CompatEntry) {
        let Some(local) = &entry.local_path else {
            return;
        };
        self.by_wire.insert(entry.wire_path.clone(), local.clone());
        self.by_local.insert(local.clone(), entry.wire_path.clone());
    }

    pub fn local_for_wire(&self, wire: &[u8]) -> Option<&[u8]> {
        self.by_wire.get(wire).map(|v| v.as_slice())
    }

    pub fn wire_for_local(&self, local: &[u8]) -> Option<&[u8]> {
        self.by_local.get(local).map(|v| v.as_slice())
    }

    /// Exact-row lookup: returns the recorded local path for `wire` as a whole,
    /// or its byte-exact identity when `wire` has no row of its own.
    ///
    /// **Note:** This primitive does **not** expand recorded aliases on parent
    /// directory prefixes and does **not** consult [`LocalNamePolicy`] against
    /// on-disk siblings. Callers materializing or removing paths under a mirror
    /// root MUST use [`resolve_wire_path`] instead so children of aliased
    /// directories resolve into the aliased directory.
    pub fn local_path_for(&self, wire: &SafeRelativePath) -> LocalRelPath {
        match self.local_for_wire(wire.as_bytes()) {
            Some(local) => LocalRelPath::parse(split_segments(local))
                .unwrap_or_else(|_| LocalRelPath::from_wire(wire)),
            None => LocalRelPath::from_wire(wire),
        }
    }

    /// Direct child names already claimed under `parent`.
    pub fn claimed_children(&self, parent: &LocalRelPath) -> Vec<Vec<u8>> {
        let prefix = parent.as_bytes();
        let mut children = Vec::new();
        for local in self.by_local.keys() {
            let child = if prefix.is_empty() {
                Some(local.as_slice())
            } else {
                local
                    .as_slice()
                    .strip_prefix(prefix.as_slice())
                    .and_then(|rest| rest.strip_prefix(b"/"))
            };
            if let Some(child) = child
                && !child.is_empty()
                && !child.contains(&b'/')
            {
                children.push(child.to_vec());
            }
        }
        children
    }

    /// Map a local path back to its wire form: an exact row match first, then
    /// the longest claiming directory prefix (children created locally under
    /// an aliased directory). Paths without a row map to themselves — only
    /// recorded aliases are reverse-mapped.
    pub fn reverse_lookup(&self, local: &[u8]) -> Option<Vec<u8>> {
        if let Some(wire) = self.by_local.get(local) {
            return Some(wire.clone());
        }
        let mut cut = local.len();
        while cut > 0 {
            if local[cut - 1] == b'/' {
                let prefix = &local[..cut - 1];
                let remainder = &local[cut..];
                if let Some(wire_prefix) = self.by_local.get(prefix) {
                    let mut wire = wire_prefix.clone();
                    if !remainder.is_empty() {
                        if !wire.is_empty() {
                            wire.push(b'/');
                        }
                        wire.extend_from_slice(remainder);
                    }
                    return Some(wire);
                }
            }
            cut -= 1;
        }
        Some(local.to_vec())
    }
}

/// A wire path resolved to its local materialization path plus the rows this
/// resolution created.
#[derive(Debug)]
pub struct ResolvedName {
    pub local: LocalRelPath,
    pub entries: Vec<CompatEntry>,
}

fn split_segments(path: &[u8]) -> Vec<Vec<u8>> {
    path.split(|b| *b == b'/')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_vec())
        .collect()
}

fn join_segments(segments: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, segment) in segments.iter().enumerate() {
        if i > 0 {
            out.push(b'/');
        }
        out.extend_from_slice(segment);
    }
    out
}

/// Resolve `wire` to its local path through the name map.
///
/// Existing rows win. A segment without a row is mapped by the policy and
/// collision-checked against on-disk siblings and other claimed names; a
/// fold-collision is aliased as `<stem> (case conflict N)<ext>` with a
/// `CaseCollision`/`NormalizationCollision` row. A real source name whose
/// display form equals an existing alias's display form keeps its own name
/// and records an `AliasNameCollision` row (AC 10).
pub fn resolve_wire_path(
    policy: &LocalNamePolicy,
    index: &mut NameMapIndex,
    wire: &SafeRelativePath,
    mut siblings: impl FnMut(&LocalRelPath) -> Result<Vec<Vec<u8>>, ContainmentError>,
) -> Result<ResolvedName, ContainmentError> {
    let wire_segments: Vec<&[u8]> = wire.segments().collect();
    let mut local_segments: Vec<Vec<u8>> = Vec::with_capacity(wire_segments.len());
    let mut entries: Vec<CompatEntry> = Vec::new();
    let mut inherited_reason: Option<NameMappingReason> = None;

    for (i, segment) in wire_segments.iter().enumerate() {
        let wire_prefix = join_segments(&wire_segments[..=i]);
        if let Some(recorded) = index.local_for_wire(&wire_prefix) {
            local_segments = split_segments(recorded);
            continue;
        }

        let parent = LocalRelPath::parse(local_segments.clone())?;
        let mut mapped: MappedSegment = policy.map_segment(segment);

        let mut taken = siblings(&parent)?;
        taken.extend(index.claimed_children(&parent));
        if let Some(reason) = taken
            .iter()
            .find_map(|name| policy.collision_reason(&mapped.name, name))
        {
            mapped = MappedSegment {
                name: free_alias(policy, &mapped.name, &taken),
                reasons: vec![reason],
            };
        } else if taken.iter().any(|name| {
            *name != mapped.name
                && LocalNamePolicy::display_local(name)
                    == LocalNamePolicy::display_local(&mapped.name)
        }) {
            mapped.reasons.push(NameMappingReason::AliasNameCollision);
        }

        let row_reason = if mapped
            .reasons
            .contains(&NameMappingReason::AliasNameCollision)
        {
            NameMappingReason::AliasNameCollision
        } else {
            mapped
                .reasons
                .first()
                .copied()
                .unwrap_or(NameMappingReason::ReservedMarker)
        };
        if let Some(reason) = mapped.reasons.first() {
            inherited_reason = inherited_reason.or(Some(*reason));
        }
        local_segments.push(mapped.name.clone());

        let local_prefix = join_segments(
            &local_segments
                .iter()
                .map(|s| s.as_slice())
                .collect::<Vec<_>>(),
        );
        if local_prefix != wire_prefix {
            entries.push(CompatEntry {
                wire_path: wire_prefix,
                local_path: Some(local_prefix),
                reason: inherited_reason.unwrap_or(row_reason),
            });
        } else if mapped
            .reasons
            .contains(&NameMappingReason::AliasNameCollision)
        {
            // The name maps onto itself on disk but collides with an alias's
            // display name: record the claim so the warning is listed.
            entries.push(CompatEntry {
                wire_path: wire_prefix,
                local_path: Some(join_segments(
                    &local_segments
                        .iter()
                        .map(|s| s.as_slice())
                        .collect::<Vec<_>>(),
                )),
                reason: NameMappingReason::AliasNameCollision,
            });
        }
    }

    for entry in &entries {
        index.insert(entry);
    }
    Ok(ResolvedName {
        local: LocalRelPath::parse(local_segments)?,
        entries,
    })
}

/// The collision alias for `name`: `<stem><marker> (case conflict N)<ext>`
/// with the smallest free `N`, free of both on-disk and claimed names.
fn free_alias(policy: &LocalNamePolicy, name: &[u8], taken: &[Vec<u8>]) -> Vec<u8> {
    let mut n = 1u32;
    loop {
        let candidate = policy.alias_segment(name, n);
        if !taken
            .iter()
            .any(|other| policy.fold(other) == policy.fold(&candidate))
        {
            return candidate;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::name_policy::{FsCapabilities, NameTarget};

    fn case_insensitive() -> LocalNamePolicy {
        LocalNamePolicy::for_target(
            NameTarget::Posix,
            FsCapabilities {
                case_insensitive: true,
                normalization_insensitive: false,
            },
        )
    }

    const ALIAS_NAME: &str = "a\u{F000} (case conflict 1).txt";
    const DOCS_ALIAS: &str = "docs\u{F000} (case conflict 1)";

    fn wire(path: &str) -> SafeRelativePath {
        SafeRelativePath::parse(path.as_bytes()).expect("valid wire path")
    }

    /// On a case-insensitive root the second name is aliased; the first keeps
    /// the plain name (AC 8), and the alias records a `CaseCollision` row.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-010)
    #[test]
    fn fold_collision_aliases_the_newcomer_and_records_the_reason() {
        let policy = case_insensitive();
        let mut index = NameMapIndex::default();
        let on_disk: Vec<Vec<u8>> = vec![b"A.txt".to_vec()];

        let first = resolve_wire_path(&policy, &mut index, &wire("a.txt"), |parent| {
            assert!(parent.as_bytes().is_empty());
            Ok(on_disk.clone())
        })
        .expect("resolve");
        assert_eq!(first.local.as_bytes(), ALIAS_NAME.as_bytes().to_vec());
        assert_eq!(
            LocalNamePolicy::display_local(&first.local.as_bytes()),
            "a (case conflict 1).txt"
        );
        assert_eq!(first.entries.len(), 1);
        assert_eq!(first.entries[0].reason, NameMappingReason::CaseCollision);
        assert_eq!(first.entries[0].wire_path, b"a.txt".to_vec());
    }

    /// A real source name equal to an alias's display form keeps its own
    /// local name, the alias keeps its mapping, and an `AliasNameCollision`
    /// row is recorded (AC 10).
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-011)
    #[test]
    fn alias_display_names_cannot_be_claimed_by_real_names() {
        let policy = case_insensitive();
        let mut index = NameMapIndex::default();
        index.insert(&CompatEntry {
            wire_path: b"a.txt".to_vec(),
            local_path: Some(ALIAS_NAME.as_bytes().to_vec()),
            reason: NameMappingReason::CaseCollision,
        });
        let on_disk: Vec<Vec<u8>> = vec![ALIAS_NAME.as_bytes().to_vec()];

        let real = resolve_wire_path(
            &policy,
            &mut index,
            &wire("a (case conflict 1).txt"),
            |_| Ok(on_disk.clone()),
        )
        .expect("resolve");
        assert_eq!(
            real.local.as_bytes(),
            b"a (case conflict 1).txt".to_vec(),
            "the real name materializes under its own distinct local name"
        );
        assert_eq!(
            index.local_for_wire(b"a.txt"),
            Some(ALIAS_NAME.as_bytes()),
            "the pre-existing alias keeps its mapping"
        );
        assert!(
            real.entries
                .iter()
                .any(|e| e.reason == NameMappingReason::AliasNameCollision),
            "an AliasNameCollision warning is recorded"
        );
    }

    /// Reverse mapping is table-driven: aliases map back to their original
    /// keys, children of aliased directories follow their claiming prefix,
    /// and unrecorded names map to themselves (AC 9).
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-012)
    #[test]
    fn reverse_mapping_uses_rows_only() {
        let mut index = NameMapIndex::default();
        index.insert(&CompatEntry {
            wire_path: b"a.txt".to_vec(),
            local_path: Some(ALIAS_NAME.as_bytes().to_vec()),
            reason: NameMappingReason::CaseCollision,
        });
        index.insert(&CompatEntry {
            wire_path: b"docs".to_vec(),
            local_path: Some(DOCS_ALIAS.as_bytes().to_vec()),
            reason: NameMappingReason::CaseCollision,
        });

        assert_eq!(
            index.reverse_lookup(ALIAS_NAME.as_bytes()),
            Some(b"a.txt".to_vec())
        );
        assert_eq!(
            index.reverse_lookup(format!("{DOCS_ALIAS}/new.txt").as_bytes()),
            Some(b"docs/new.txt".to_vec())
        );
        assert_eq!(
            index.reverse_lookup(b"plain.txt"),
            Some(b"plain.txt".to_vec())
        );
        assert_eq!(
            index.reverse_lookup(b"docs/child.txt"),
            Some(b"docs/child.txt".to_vec())
        );
    }

    /// Recorded mappings win over re-mapping, so a wire path keeps its local
    /// name across syncs.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-010)
    #[test]
    fn recorded_mappings_are_stable_across_syncs() {
        let policy = case_insensitive();
        let mut index = NameMapIndex::default();
        index.insert(&CompatEntry {
            wire_path: b"a.txt".to_vec(),
            local_path: Some(ALIAS_NAME.as_bytes().to_vec()),
            reason: NameMappingReason::CaseCollision,
        });

        let resolved = resolve_wire_path(&policy, &mut index, &wire("a.txt"), |_| {
            Ok(vec![b"A.txt".to_vec(), ALIAS_NAME.as_bytes().to_vec()])
        })
        .expect("resolve");
        assert_eq!(resolved.local.as_bytes(), ALIAS_NAME.as_bytes().to_vec());
        assert!(
            resolved.entries.is_empty(),
            "no new rows for a recorded path"
        );
    }

    /// A child under a directory materialized as a collision alias resolves
    /// into that aliased directory (`docs/new.txt` -> `docs\u{F000} (case conflict 1)/new.txt`).
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-010)
    #[test]
    fn child_under_recorded_directory_alias_resolves_into_aliased_directory() {
        let policy = case_insensitive();
        let mut index = NameMapIndex::default();
        index.insert(&CompatEntry {
            wire_path: b"docs".to_vec(),
            local_path: Some(DOCS_ALIAS.as_bytes().to_vec()),
            reason: NameMappingReason::CaseCollision,
        });

        let resolved = resolve_wire_path(&policy, &mut index, &wire("docs/new.txt"), |_| {
            Ok(Vec::new())
        })
        .expect("resolve");
        assert_eq!(
            resolved.local.as_bytes(),
            format!("{DOCS_ALIAS}/new.txt").into_bytes(),
            "child must resolve inside the recorded aliased parent directory"
        );
    }

    /// On a case-sensitive root with an empty name map every segment maps onto
    /// itself: the resolved path is the wire path byte for byte and no row is
    /// recorded. This is the common case, and the aliased-parent resolution
    /// must leave it unchanged.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-010)
    #[test]
    fn an_empty_name_map_on_a_case_sensitive_root_is_the_identity() {
        let policy = LocalNamePolicy::for_target(
            NameTarget::Posix,
            FsCapabilities {
                case_insensitive: false,
                normalization_insensitive: false,
            },
        );
        let mut index = NameMapIndex::default();

        let resolved = resolve_wire_path(&policy, &mut index, &wire("docs/new.txt"), |_| {
            Ok(vec![b"docs".to_vec(), b"other.txt".to_vec()])
        })
        .expect("resolve");
        assert_eq!(resolved.local.as_bytes(), b"docs/new.txt".to_vec());
        assert!(
            resolved.entries.is_empty(),
            "an identity mapping records no rows"
        );
    }
}
