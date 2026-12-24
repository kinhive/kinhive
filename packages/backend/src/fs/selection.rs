//! Read-mirror selection (`.kinhive-select`): which paths of a joined Space
//! this node downloads.
//!
//! The selection is local policy at the mirror root and never travels: it
//! decides what is fetched and materialized here, not what the node is
//! authorized to read.
//!
//! The file is an inclusion list. `+ path` includes, `- path` excludes, the
//! most specific matching rule wins, and no directory prunes its subtree, so
//! `+ photos/` takes the whole folder including files that appear later while
//! `+ docs/a.pdf` takes that one path and nothing else. A `-` below a `+`
//! carves out an exception and a `+` below a `-` restores one.
//!
//! The asymmetry with `.kinhiveignore` is deliberate. Publication stays
//! conservative: a negation below an excluded directory must not publish what
//! the owner considered hidden. Download selection has to express "this folder
//! minus one subfolder" and "exactly these files, nothing new", and gitignore's
//! subtree pruning makes both unwritable.

use std::path::Path;

use super::ignore_patterns::{Segment, compile_segments, segments_match, strip_trailing_spaces};

/// File name of the read-mirror selection file at the mirror root.
///
/// A separate name from `.kinhiveignore` because that file means "do not
/// publish" on a write-capable share; this one means "do not download" on a
/// read mirror, and one word must not carry two meanings depending on
/// capability.
pub const SELECT_FILE_NAME: &str = ".kinhive-select";

/// A `+`/`-` line of a selection file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SelectRule {
    /// The path exactly as written, without its `+`/`-` prefix.
    pattern: String,
    /// `true` for `+`, `false` for `-`.
    include: bool,
    dir_only: bool,
    anchored: bool,
    segments: Vec<Segment>,
}

impl SelectRule {
    fn matches(&self, path_segments: &[&str], is_dir: bool) -> bool {
        self.match_specificity(path_segments, is_dir).is_some()
    }

    /// How many path segments this rule matched, or `None` when it does not
    /// match. The count is the rule's specificity: a rule naming a deeper path
    /// is more specific than a basename catch-all.
    fn match_specificity(&self, path_segments: &[&str], is_dir: bool) -> Option<usize> {
        if self.dir_only && !is_dir {
            return None;
        }
        let matched = if self.anchored {
            segments_match(&self.segments, path_segments)
        } else {
            (0..path_segments.len()).any(|i| segments_match(&self.segments, &path_segments[i..]))
        };
        matched.then_some(self.segments.len())
    }

    /// Whether this rule names `path`, evaluating its ancestors as directories
    /// so a folder rule covers its whole subtree.
    fn matches_path(&self, path: &str) -> bool {
        for (idx, _) in path.match_indices('/') {
            if self.matches(&path[..idx].split('/').collect::<Vec<_>>(), true) {
                return true;
            }
        }
        let segments: Vec<&str> = path.split('/').collect();
        self.matches(&segments, false)
    }
}

/// A selection file that could not be parsed, with the line that broke it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionParseError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for SelectionParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for SelectionParseError {}

/// Parsed rules of one `.kinhive-select` file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectionRules {
    rules: Vec<SelectRule>,
}

impl SelectionRules {
    /// Parse selection text. Blank lines and `#` comments are skipped; every
    /// other line must start with `+` or `-`.
    pub fn parse(text: &str) -> Result<Self, SelectionParseError> {
        let mut rules = Vec::new();
        for (idx, line) in text.lines().enumerate() {
            let number = idx + 1;
            // `strip_trailing_spaces` keeps a trailing space that is escaped
            // with `\\ `, so only the leading side is trimmed here.
            let trimmed = strip_trailing_spaces(line);
            let trimmed = trimmed.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let (include, rest) = match trimmed.as_bytes().first() {
                Some(b'+') => (true, &trimmed[1..]),
                Some(b'-') => (false, &trimmed[1..]),
                _ => {
                    return Err(SelectionParseError {
                        line: number,
                        message: format!(
                            "expected `+` or `-` at the start of a rule, found `{trimmed}`"
                        ),
                    });
                }
            };
            let rule = parse_select_rule(include, rest.trim_start()).ok_or_else(|| {
                SelectionParseError {
                    line: number,
                    message: format!("`{trimmed}` names no path"),
                }
            })?;
            rules.push(rule);
        }
        Ok(Self { rules })
    }

    /// Number of `+`/`-` rules.
    pub fn rule_count(&self) -> usize {
        self.rules.len()
    }

    /// One `(effect, pattern, matched, overridden)` row per rule, evaluated
    /// against the manifest paths the caller passes.
    pub fn rule_spans(&self, paths: &[String]) -> Vec<(&'static str, String, usize, bool)> {
        self.rules
            .iter()
            .enumerate()
            .map(|(idx, rule)| {
                let matched = paths.iter().filter(|path| rule.matches_path(path)).count();
                let overridden = paths.iter().any(|path| {
                    rule.matches_path(path)
                        && self.rules[idx + 1..]
                            .iter()
                            .any(|later| later.matches_path(path))
                });
                (
                    if rule.include { "include" } else { "exclude" },
                    rule.pattern.clone(),
                    matched,
                    overridden,
                )
            })
            .collect()
    }

    /// Whether `rel_path` is selected for download.
    pub fn selects(&self, rel_path: &str, is_dir: bool) -> bool {
        self.decide(rel_path, is_dir)
            .is_some_and(|decision| decision.include)
    }

    /// The rule that decides `rel_path`, if any rule matches it or one of its
    /// ancestors.
    ///
    /// [`Self::selects`] is this same walk: one implementation, so the answer a
    /// caller gets for "is it selected" and the answer for "which rule decided
    /// it" cannot disagree.
    pub fn decide(&self, rel_path: &str, is_dir: bool) -> Option<SelectionDecision<'_>> {
        let mut best: Option<(usize, usize, &SelectRule, bool)> = None;
        for (idx, _) in rel_path.match_indices('/') {
            self.consider(&rel_path[..idx], true, true, &mut best);
        }
        self.consider(rel_path, is_dir, false, &mut best);
        best.map(|(_, _, rule, via_ancestor)| SelectionDecision {
            include: rule.include,
            pattern: &rule.pattern,
            via_ancestor,
        })
    }

    /// Fold every rule matching `path` into the running best decision.
    ///
    /// A decision is ordered by `(specificity, rule index)`: a rule that names
    /// more segments wins, and on equal specificity the later rule wins. The
    /// leaf and every ancestor are folded through the same comparison, so a
    /// folder rule is not silently undone by a basename catch-all matching the
    /// file inside it.
    fn consider<'a>(
        &'a self,
        path: &str,
        is_dir: bool,
        via_ancestor: bool,
        best: &mut Option<(usize, usize, &'a SelectRule, bool)>,
    ) {
        let segments: Vec<&str> = path.split('/').collect();
        for (index, rule) in self.rules.iter().enumerate() {
            let Some(specificity) = rule.match_specificity(&segments, is_dir) else {
                continue;
            };
            let candidate = (specificity, index, rule, via_ancestor);
            let better = match best {
                Some((current_spec, current_index, _, _)) => {
                    (specificity, index) >= (*current_spec, *current_index)
                }
                None => true,
            };
            if better {
                *best = Some(candidate);
            }
        }
    }
}

/// The rule that decided one path, and whether it named the path itself or an
/// ancestor directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionDecision<'a> {
    /// `true` for a `+` rule, `false` for a `-` rule.
    pub include: bool,
    /// The rule as written, without its `+`/`-` prefix.
    pub pattern: &'a str,
    /// The rule matched an ancestor directory, so it covers this path by
    /// inheritance rather than by naming it.
    pub via_ancestor: bool,
}

fn parse_select_rule(include: bool, written: &str) -> Option<SelectRule> {
    if written.is_empty() {
        return None;
    }
    let (dir_only, body) = match written.strip_suffix('/') {
        Some(rest) => (true, rest),
        None => (false, written),
    };
    if body.is_empty() {
        return None;
    }
    let (anchored, body) = match body.strip_prefix('/') {
        Some(rest) => (true, rest),
        None => (body.contains('/'), body),
    };
    let segments = compile_segments(body);
    if segments.is_empty() {
        return None;
    }
    Some(SelectRule {
        // The trailing slash is what tells a reader the rule names a
        // directory, so the pattern is reported exactly as written.
        pattern: written.to_string(),
        include,
        dir_only,
        anchored,
        segments,
    })
}

/// File-backed read-mirror selection for one mirror root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionMatcher {
    rules: SelectionRules,
    digest: Option<iroh_blobs::Hash>,
    error: Option<SelectionParseError>,
    /// No selection file at the mirror root. Absence means "mirror everything",
    /// while a present-but-empty file is an empty inclusion list and selects
    /// nothing — the two states a user reaches by deleting the file versus
    /// clearing it.
    absent: bool,
}

impl Default for SelectionMatcher {
    fn default() -> Self {
        Self {
            rules: SelectionRules::default(),
            digest: None,
            error: None,
            absent: true,
        }
    }
}

impl SelectionMatcher {
    /// Matcher with no rules: every path is selected.
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn from_rules(rules: SelectionRules) -> Self {
        Self {
            rules,
            digest: None,
            error: None,
            absent: false,
        }
    }

    /// Load `<root>/.kinhive-select`. A missing or unreadable file selects
    /// everything.
    pub async fn load(root: &Path) -> Self {
        let mut matcher = Self::empty();
        matcher.refresh(root).await;
        matcher
    }

    /// Re-read the selection file and return `true` when the parsed rules
    /// changed. Content-addressed via BLAKE3 (`iroh_blobs::Hash::new`) for the
    /// same reason as `IgnoreMatcher::refresh`: a same-size rewrite inside one
    /// filesystem `mtime` tick must not be missed.
    pub async fn refresh(&mut self, root: &Path) -> bool {
        let path = root.join(SELECT_FILE_NAME);
        let bytes = match tokio::fs::metadata(&path).await {
            Ok(meta) if meta.is_file() => tokio::fs::read(&path).await.ok(),
            _ => None,
        };
        let digest = bytes.as_deref().map(iroh_blobs::Hash::new);
        if digest == self.digest {
            return false;
        }
        let (rules, error) = match bytes
            .as_deref()
            .and_then(|raw| std::str::from_utf8(raw).ok())
        {
            Some(text) => match SelectionRules::parse(text) {
                Ok(rules) => (rules, None),
                Err(err) => (SelectionRules::default(), Some(err)),
            },
            None => (SelectionRules::default(), None),
        };
        let absent = bytes.is_none();
        self.digest = digest;
        let changed = rules != self.rules || error != self.error || absent != self.absent;
        self.rules = rules;
        self.error = error;
        self.absent = absent;
        changed
    }

    /// The digest of the file these rules came from; `None` without one. Two
    /// equal digests plan alike.
    pub fn digest(&self) -> Option<iroh_blobs::Hash> {
        self.digest
    }

    /// The parse error of the current file, when it has one.
    pub fn error(&self) -> Option<&SelectionParseError> {
        self.error.as_ref()
    }

    /// Whether `rel_path` (share-relative, `/`-separated) is selected for
    /// download. The selection file itself is never selected, and an
    /// unparseable file selects nothing: a typo must not turn into a full
    /// download of the Space.
    pub fn selects_rel(&self, rel_path: &str, is_dir: bool) -> bool {
        if rel_path == SELECT_FILE_NAME || self.error.is_some() {
            return false;
        }
        if self.absent {
            return true;
        }
        self.rules.selects(rel_path, is_dir)
    }

    /// Whether a wire-form (UTF-8) path is selected for download.
    pub fn selects_wire(&self, wire: &[u8], is_dir: bool) -> bool {
        std::str::from_utf8(wire).is_ok_and(|rel| self.selects_rel(rel, is_dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_rules(text: &str) -> SelectionRules {
        SelectionRules::parse(text).expect("parse")
    }

    /// A `+ folder/` rule covers the whole subtree, including paths that do not
    /// exist yet; a `+ file` rule covers that path only.
    ///
    /// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-015)
    #[test]
    fn a_folder_rule_is_recursive_and_a_file_rule_is_exact() {
        let rules = parse_rules("+ photos/\n+ docs/a.pdf\n");
        assert!(rules.selects("photos/x.jpg", false));
        assert!(rules.selects("photos/deep/y.jpg", false));
        assert!(rules.selects("photos", true));
        assert!(rules.selects("docs/a.pdf", false));
        assert!(!rules.selects("docs/b.pdf", false));
        assert!(!rules.selects("docs/new.pdf", false));
        assert!(
            !rules.selects("docs", true),
            "the folder itself is not named"
        );
        assert!(!rules.selects("elsewhere.txt", false));
    }

    /// A `-` below a `+` carves out an exception, and a `+` below a `-`
    /// restores a subtree. Neither prunes.
    ///
    /// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-015)
    #[test]
    fn the_most_specific_rule_wins_without_pruning() {
        let rules = parse_rules("+ photos/\n- photos/raw/\n");
        assert!(rules.selects("photos/x.jpg", false));
        assert!(!rules.selects("photos/raw/y.jpg", false));
        assert!(!rules.selects("photos/raw", true));

        let restored = parse_rules("+ photos/\n- photos/raw/\n+ photos/raw/keep/\n");
        assert!(!restored.selects("photos/raw/y.jpg", false));
        assert!(restored.selects("photos/raw/keep/z.jpg", false));

        let everything = parse_rules("+ *\n- *.iso\n");
        assert!(everything.selects("docs/notes.md", false));
        assert!(!everything.selects("router.iso", false));
        assert!(!everything.selects("docs/manuals/router.iso", false));
    }

    /// A rule without `+`/`-` is reported with its line number instead of being
    /// guessed at.
    #[test]
    fn malformed_files_name_the_offending_line() {
        let err =
            SelectionRules::parse("+ ok/\nphotos/\n").expect_err("a bare pattern is not a rule");
        assert_eq!(err.line, 2);

        let err = SelectionRules::parse("+\n").expect_err("a rule with no path");
        assert_eq!(err.line, 1);
    }

    /// An empty file is an empty inclusion list, which selects nothing; a
    /// missing file still selects everything.
    #[tokio::test]
    async fn an_empty_file_selects_nothing_but_a_missing_file_selects_all() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = SelectionMatcher::load(dir.path()).await;
        assert!(missing.selects_rel("anything.bin", false));

        tokio::fs::write(dir.path().join(SELECT_FILE_NAME), "")
            .await
            .expect("write");
        let empty = SelectionMatcher::load(dir.path()).await;
        assert!(!empty.selects_rel("anything.bin", false));
    }

    /// The selection file is never selected.
    #[tokio::test]
    async fn the_selection_file_is_never_selected() {
        let dir = tempfile::tempdir().expect("tempdir");
        tokio::fs::write(dir.path().join(SELECT_FILE_NAME), "+ *\n")
            .await
            .expect("write");
        let matcher = SelectionMatcher::load(dir.path()).await;
        assert!(!matcher.selects_rel(SELECT_FILE_NAME, false));
        assert!(matcher.selects_rel("x.txt", false));
    }

    /// An unparseable file selects nothing and reports the error, so a typo
    /// cannot trigger a full download of the Space.
    #[tokio::test]
    async fn an_unparseable_file_selects_nothing_and_keeps_the_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        tokio::fs::write(dir.path().join(SELECT_FILE_NAME), "not-a-rule\n")
            .await
            .expect("write");

        let matcher = SelectionMatcher::load(dir.path()).await;
        assert!(matcher.error().is_some());
        assert_eq!(matcher.error().map(|e| e.line), Some(1));
        assert!(!matcher.selects_rel("anything.bin", false));
    }

    /// A changed file is re-read and reported as a rules change.
    #[tokio::test]
    async fn refresh_tracks_rule_changes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(SELECT_FILE_NAME);
        tokio::fs::write(&path, "+ notes.txt\n")
            .await
            .expect("write");
        let mut matcher = SelectionMatcher::load(dir.path()).await;
        assert!(matcher.selects_rel("notes.txt", false));

        assert!(!matcher.refresh(dir.path()).await, "unchanged file");

        tokio::fs::write(&path, "+ other.txt\n")
            .await
            .expect("rewrite");
        assert!(matcher.refresh(dir.path()).await, "rules changed");
        assert!(!matcher.selects_rel("notes.txt", false));
        assert!(matcher.selects_rel("other.txt", false));
    }

    /// A same-size rewrite inside one filesystem `mtime` tick is still picked
    /// up, or a selection change silently fails to re-plan.
    ///
    /// Spec: specs/watcher-behavior.md § "Ignore Patterns" (WATCH-010)
    #[tokio::test]
    async fn refresh_detects_a_same_size_rewrite_within_one_mtime_tick() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(SELECT_FILE_NAME);
        std::fs::write(&path, "+ a.log\n").expect("write");
        let initial_mtime = std::fs::metadata(&path)
            .expect("meta")
            .modified()
            .expect("mtime");

        let mut matcher = SelectionMatcher::load(dir.path()).await;
        assert!(matcher.selects_rel("a.log", false));

        std::fs::write(&path, "+ a.txt\n").expect("rewrite same size");
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("open");
        file.set_times(std::fs::FileTimes::new().set_modified(initial_mtime))
            .expect("pin mtime to initial tick");
        drop(file);

        assert!(
            matcher.refresh(dir.path()).await,
            "a same-size rewrite with an identical mtime must still refresh the selection"
        );
        assert!(!matcher.selects_rel("a.log", false));
        assert!(matcher.selects_rel("a.txt", false));
    }
    /// A trailing space survives when escaped with `\\ `, and a `\\` inside a
    /// rule path escapes the next character.
    ///
    /// Spec: specs/sync-reconciliation.md § "Selective Sync" (SYNC-015)
    #[test]
    fn an_escaped_space_is_part_of_the_path() {
        let trailing = parse_rules("+ file\\ \n");
        assert!(
            trailing.selects("file ", false),
            "an escaped trailing space belongs to the name"
        );
        assert!(!trailing.selects("file", false));

        let inner = parse_rules("+ a\\ b.txt\n");
        assert!(inner.selects("a b.txt", false));
        assert!(!inner.selects("ab.txt", false));

        let unescaped = parse_rules("+ file   \n");
        assert!(
            unescaped.selects("file", false),
            "unescaped trailing spaces are stripped"
        );
    }
}
