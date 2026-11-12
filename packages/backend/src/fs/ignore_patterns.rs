//! Per-share ignore rules (`.kinhiveignore`, gitignore syntax).
//!
//! Story 109 (owner pick: variant 3). A share root may carry a
//! `.kinhiveignore` file; every path the watcher would publish is checked
//! against its patterns first. See `specs/watcher-behavior.md` § "Ignore
//! Patterns".
//!
//! Matching is against the share-relative wire path (forward slashes). A
//! pattern without a slash matches the last path segment at any depth; a
//! leading or interior slash anchors the pattern to the share root. A trailing
//! `/` restricts a pattern to directories, `!` negates (last match wins), and
//! exclusion of a directory excludes its whole subtree — a negation cannot
//! re-include a file below an excluded directory.

use std::path::Path;

/// File name of the per-share ignore file at the share root. Only the root
/// copy is configuration; nested files with this name are ordinary files.
pub const IGNORE_FILE_NAME: &str = ".kinhiveignore";

/// File name of the read-mirror selection file at the mirror root.
///
/// A separate name from [`IGNORE_FILE_NAME`] because that file means "do not
/// publish" on a write-capable share; this one means "do not download" on a
/// read mirror, and one word must not carry two meanings depending on
/// capability.
pub const SELECT_FILE_NAME: &str = ".kinhive-select";

#[derive(Debug, Clone, PartialEq, Eq)]
enum Atom {
    Literal(char),
    AnyChar,
    Star,
    Class {
        negated: bool,
        ranges: Vec<(char, char)>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Segment {
    DoubleStar,
    Glob(Vec<Atom>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Rule {
    negated: bool,
    dir_only: bool,
    anchored: bool,
    segments: Vec<Segment>,
}

/// Parsed rules of one `.kinhiveignore` file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IgnoreRules {
    rules: Vec<Rule>,
}

impl IgnoreRules {
    /// Parse gitignore-syntax text. Blank lines, `#` comment lines and
    /// trailing whitespace are skipped.
    pub fn parse(text: &str) -> Self {
        let rules = text.lines().filter_map(parse_line).collect();
        Self { rules }
    }

    /// Whether `rel_path` (share-relative, `/`-separated) is excluded.
    ///
    /// Exclusion of any ancestor directory excludes the path regardless of
    /// negations below it (gitignore semantics).
    pub fn is_excluded(&self, rel_path: &str, is_dir: bool) -> bool {
        for (idx, _) in rel_path.match_indices('/') {
            if self.eval(&rel_path[..idx], true) {
                return true;
            }
        }
        self.eval(rel_path, is_dir)
    }

    fn eval(&self, path: &str, is_dir: bool) -> bool {
        let segments: Vec<&str> = path.split('/').collect();
        let mut excluded = false;
        for rule in &self.rules {
            if rule.matches(&segments, is_dir) {
                excluded = !rule.negated;
            }
        }
        excluded
    }
}

impl Rule {
    fn matches(&self, path_segments: &[&str], is_dir: bool) -> bool {
        if self.dir_only && !is_dir {
            return false;
        }
        if self.anchored {
            segments_match(&self.segments, path_segments)
        } else {
            (0..path_segments.len()).any(|i| segments_match(&self.segments, &path_segments[i..]))
        }
    }
}

fn segments_match(pattern: &[Segment], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((Segment::DoubleStar, rest)) => {
            (0..=path.len()).any(|i| segments_match(rest, &path[i..]))
        }
        Some((Segment::Glob(atoms), rest)) => match path.split_first() {
            Some((segment, tail)) => {
                let chars: Vec<char> = segment.chars().collect();
                atoms_match(atoms, &chars) && segments_match(rest, tail)
            }
            None => false,
        },
    }
}

fn atoms_match(atoms: &[Atom], chars: &[char]) -> bool {
    match atoms.split_first() {
        None => chars.is_empty(),
        Some((Atom::Star, rest)) => (0..=chars.len()).any(|i| atoms_match(rest, &chars[i..])),
        Some((atom, rest)) => match chars.split_first() {
            Some((c, tail)) if atom_matches(atom, *c) => atoms_match(rest, tail),
            _ => false,
        },
    }
}

fn atom_matches(atom: &Atom, c: char) -> bool {
    match atom {
        Atom::Literal(l) => *l == c,
        Atom::AnyChar => true,
        Atom::Star => true,
        Atom::Class { negated, ranges } => {
            let in_class = ranges.iter().any(|(lo, hi)| *lo <= c && c <= *hi);
            in_class != *negated
        }
    }
}

fn parse_line(line: &str) -> Option<Rule> {
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let mut s = line;
    // A `\` escapes the leading `#`/`!` and the trailing space.
    if s.starts_with("\\#") || s.starts_with("\\!") {
        s = &s[1..];
    }
    let s = strip_trailing_spaces(s);
    if s.is_empty() {
        return None;
    }

    let (negated, s) = match s.strip_prefix('!') {
        Some(rest) => (true, rest),
        None => (false, s),
    };
    if s.is_empty() {
        return None;
    }

    let (dir_only, s) = match s.strip_suffix('/') {
        Some(rest) => (true, rest),
        None => (false, s),
    };
    if s.is_empty() {
        return None;
    }

    let (anchored, s) = if let Some(rest) = s.strip_prefix('/') {
        (true, rest)
    } else {
        (s.contains('/'), s)
    };

    let segments = compile_segments(s);
    if segments.is_empty() {
        return None;
    }
    Some(Rule {
        negated,
        dir_only,
        anchored,
        segments,
    })
}

fn strip_trailing_spaces(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut end = bytes.len();
    while end > 0 && bytes[end - 1] == b' ' {
        let mut backslashes = 0;
        let mut i = end - 1;
        while i > 0 && bytes[i - 1] == b'\\' {
            backslashes += 1;
            i -= 1;
        }
        if backslashes % 2 == 1 {
            break;
        }
        end -= 1;
    }
    &s[..end]
}

fn compile_segments(pattern: &str) -> Vec<Segment> {
    pattern
        .split('/')
        .filter(|seg| !seg.is_empty())
        .map(|seg| {
            if seg == "**" {
                Segment::DoubleStar
            } else {
                Segment::Glob(compile_atoms(seg))
            }
        })
        .collect()
}

fn compile_atoms(segment: &str) -> Vec<Atom> {
    let chars: Vec<char> = segment.chars().collect();
    let mut atoms = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' if i + 1 < chars.len() => {
                atoms.push(Atom::Literal(chars[i + 1]));
                i += 2;
            }
            '?' => {
                atoms.push(Atom::AnyChar);
                i += 1;
            }
            '*' => {
                if !matches!(atoms.last(), Some(Atom::Star)) {
                    atoms.push(Atom::Star);
                }
                i += 1;
            }
            '[' => match compile_class(&chars[i..]) {
                Some((atom, consumed)) => {
                    atoms.push(atom);
                    i += consumed;
                }
                None => {
                    atoms.push(Atom::Literal('['));
                    i += 1;
                }
            },
            c => {
                atoms.push(Atom::Literal(c));
                i += 1;
            }
        }
    }
    atoms
}

/// Compile a `[...]` character class at the head of `chars`. Returns the atom
/// and how many characters it consumed, or `None` when the class is not
/// closed (then `[` is a literal).
fn compile_class(chars: &[char]) -> Option<(Atom, usize)> {
    let mut i = 1;
    let negated = matches!(chars.get(i), Some('!') | Some('^'));
    if negated {
        i += 1;
    }
    let mut ranges = Vec::new();
    let mut first = true;
    loop {
        let c = *chars.get(i)?;
        i += 1;
        if c == ']' && !first {
            return Some((Atom::Class { negated, ranges }, i));
        }
        first = false;
        let lo = if c == '\\' {
            let escaped = *chars.get(i)?;
            i += 1;
            escaped
        } else {
            c
        };
        if chars.get(i) == Some(&'-') && chars.get(i + 1).is_some_and(|n| *n != ']') {
            i += 1;
            let hi = if chars[i] == '\\' {
                i += 1;
                *chars.get(i)?
            } else {
                chars[i]
            };
            i += 1;
            ranges.push((lo.min(hi), lo.max(hi)));
        } else {
            ranges.push((lo, lo));
        }
    }
}

/// File-backed matcher for one share root.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IgnoreMatcher {
    rules: IgnoreRules,
    digest: Option<iroh_blobs::Hash>,
}

impl IgnoreMatcher {
    /// Matcher with no rules: nothing is excluded.
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn from_rules(rules: IgnoreRules) -> Self {
        Self {
            rules,
            digest: None,
        }
    }

    /// Load `<root>/.kinhiveignore`. A missing or unreadable file yields
    /// empty rules (everything syncs).
    pub async fn load(root: &Path) -> Self {
        let mut matcher = Self::empty();
        matcher.refresh(root).await;
        matcher
    }

    /// Re-read the ignore file and return `true` when the parsed rules changed.
    /// Content-addressed via BLAKE3 (`iroh_blobs::Hash::new`) so same-size
    /// rewrites inside a single filesystem `mtime` tick are never missed.
    /// Callers holding derived state (scan caches) must drop it when this
    /// returns `true`.
    pub async fn refresh(&mut self, root: &Path) -> bool {
        let path = root.join(IGNORE_FILE_NAME);
        let bytes = match tokio::fs::metadata(&path).await {
            Ok(meta) if meta.is_file() => tokio::fs::read(&path).await.ok(),
            _ => None,
        };
        let digest = bytes.as_deref().map(iroh_blobs::Hash::new);
        if digest == self.digest {
            return false;
        }
        let rules = match bytes
            .as_deref()
            .and_then(|raw| std::str::from_utf8(raw).ok())
        {
            Some(text) => IgnoreRules::parse(text),
            None => IgnoreRules::default(),
        };
        self.digest = digest;
        if rules != self.rules {
            self.rules = rules;
            return true;
        }
        false
    }

    /// Whether `rel_path` (share-relative, `/`-separated) is excluded. The
    /// root `.kinhiveignore` is always excluded — it is local policy and
    /// never published.
    pub fn excludes_rel(&self, rel_path: &str, is_dir: bool) -> bool {
        rel_path == IGNORE_FILE_NAME || self.rules.is_excluded(rel_path, is_dir)
    }

    /// Whether a wire-form (UTF-8) path is excluded.
    pub fn excludes_wire(&self, wire: &[u8], is_dir: bool) -> bool {
        std::str::from_utf8(wire).is_ok_and(|rel| self.excludes_rel(rel, is_dir))
    }

    /// Whether `full_path` under `root` is excluded. Paths that do not
    /// resolve under the root or are not valid wire paths are not excluded
    /// here; their publication is rejected elsewhere.
    pub fn excludes_path(&self, full_path: &Path, root: &Path, is_dir: bool) -> bool {
        crate::sync::wire_path::wire_path_under_root(full_path, root)
            .is_some_and(|wire| self.excludes_wire(wire.as_bytes(), is_dir))
    }
}

/// File-backed read-mirror selection: which paths of a joined Space this node
/// downloads.
///
/// The selection is local policy at the mirror root and never travels: it
/// decides what is fetched and materialized here, not what the node is
/// authorized to read. The file is parsed with the same gitignore-syntax rules
/// as `.kinhiveignore`, and it is itself never mirrored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectionMatcher {
    rules: IgnoreRules,
    digest: Option<iroh_blobs::Hash>,
}

impl SelectionMatcher {
    /// Matcher with no rules: every path is selected.
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn from_rules(rules: IgnoreRules) -> Self {
        Self {
            rules,
            digest: None,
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
        let rules = match bytes
            .as_deref()
            .and_then(|raw| std::str::from_utf8(raw).ok())
        {
            Some(text) => IgnoreRules::parse(text),
            None => IgnoreRules::default(),
        };
        self.digest = digest;
        if rules != self.rules {
            self.rules = rules;
            return true;
        }
        false
    }

    /// Whether `rel_path` (share-relative, `/`-separated) is selected for
    /// download. The root selection file is never selected — it is local
    /// policy and is never mirrored.
    pub fn selects_rel(&self, rel_path: &str, is_dir: bool) -> bool {
        rel_path != SELECT_FILE_NAME && !self.rules.is_excluded(rel_path, is_dir)
    }

    /// Whether a wire-form (UTF-8) path is selected for download.
    pub fn selects_wire(&self, wire: &[u8], is_dir: bool) -> bool {
        std::str::from_utf8(wire).is_ok_and(|rel| self.selects_rel(rel, is_dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn excluded(rules: &IgnoreRules, rel_path: &str) -> bool {
        rules.is_excluded(rel_path, false)
    }

    /// Blank lines and `#` comments are skipped; nothing is excluded without
    /// rules.
    #[test]
    fn comments_and_blanks_are_skipped() {
        let rules = IgnoreRules::parse("# comment\n\n   \n#*.txt\n");
        assert!(!excluded(&rules, "anything.txt"));
        assert!(!excluded(&rules, "x/nested.log"));
        assert!(!IgnoreRules::default().is_excluded("x", false));
    }

    /// Gitignore syntax semantics: basename vs anchored patterns, `**`,
    /// `?`, `[...]`, trailing-space stripping and escapes.
    ///
    /// Spec: specs/watcher-behavior.md § "Ignore Patterns" [WATCH-001]
    #[test]
    fn gitignore_syntax_is_honored() {
        let rules = IgnoreRules::parse(
            "*.log\n\
             build/\n\
             /anchored.txt\n\
             docs/**/*.tmp\n\
             v?.txt\n\
             [ab].dat\n\
             keep! \n\
             \\#hash.txt\n\
             a/b.txt\n",
        );

        // Unanchored patterns match the basename at any depth.
        assert!(excluded(&rules, "x.log"));
        assert!(excluded(&rules, "deep/nested/x.log"));
        assert!(!excluded(&rules, "x.log.txt"));

        // A trailing `/` restricts the pattern to directories.
        assert!(rules.is_excluded("build", true));
        assert!(!excluded(&rules, "build"));
        assert!(!excluded(&rules, "mybuild/file"));

        // A leading `/` anchors to the share root.
        assert!(excluded(&rules, "anchored.txt"));
        assert!(!excluded(&rules, "sub/anchored.txt"));

        // `**` spans directories; `?` stays within one segment.
        assert!(excluded(&rules, "docs/a.tmp"));
        assert!(excluded(&rules, "docs/x/y/z.tmp"));
        assert!(!excluded(&rules, "docs/x/y/z.tmpl"));
        assert!(excluded(&rules, "v1.txt"));
        assert!(!excluded(&rules, "v12.txt"));

        // Character classes.
        assert!(excluded(&rules, "a.dat"));
        assert!(excluded(&rules, "b.dat"));
        assert!(!excluded(&rules, "c.dat"));

        // Trailing spaces are stripped unless escaped; `\#` is a literal.
        assert!(excluded(&rules, "keep!"));
        assert!(excluded(&rules, "#hash.txt"));

        // An interior slash anchors the pattern.
        assert!(excluded(&rules, "a/b.txt"));
        assert!(!excluded(&rules, "x/a/b.txt"));
    }

    /// `!` negates and the last matching pattern wins; an excluded directory
    /// still wins over a negation below it.
    ///
    /// Spec: specs/watcher-behavior.md § "Ignore Patterns" [WATCH-001]
    #[test]
    fn negation_re_includes_until_the_last_match() {
        let rules = IgnoreRules::parse("*.log\n!important.log\nlogs/\n!logs/keep.log\n");
        assert!(excluded(&rules, "other.log"));
        assert!(!excluded(&rules, "important.log"));
        assert!(excluded(&rules, "logs/keep.log"));
        assert!(rules.is_excluded("logs/other.log", false));
    }

    /// Exclusion of a directory excludes its whole subtree.
    ///
    /// Spec: specs/watcher-behavior.md § "Ignore Patterns" [WATCH-001]
    #[test]
    fn excluded_directories_prune_their_subtree() {
        let rules = IgnoreRules::parse("secret/\n");
        assert!(excluded(&rules, "secret/key.pem"));
        assert!(excluded(&rules, "secret/deep/nested.txt"));
        assert!(rules.is_excluded("secret", true));
        assert!(!excluded(&rules, "not-secret/key.pem"));
    }

    /// The matcher resolves exclusion for relative, wire and full paths.
    #[tokio::test]
    async fn matcher_covers_rel_wire_and_full_paths() {
        let dir = tempfile::tempdir().expect("tempdir");
        tokio::fs::write(dir.path().join(IGNORE_FILE_NAME), "*.log\n")
            .await
            .expect("write ignore file");
        let matcher = IgnoreMatcher::load(dir.path()).await;

        assert!(matcher.excludes_rel("x.log", false));
        assert!(matcher.excludes_rel("a/b.log", false));
        assert!(!matcher.excludes_rel("x.txt", false));
        assert!(matcher.excludes_wire(b"deep/x.log", false));
        assert!(!matcher.excludes_wire(b"deep/x.txt", false));
        assert!(
            matcher.excludes_path(&dir.path().join("deep/x.log"), dir.path(), false),
            "full paths resolve to the excluded wire path"
        );
    }

    /// The root `.kinhiveignore` is never published; nested files with the
    /// same name are ordinary files.
    ///
    /// Spec: specs/watcher-behavior.md § "Ignore Patterns" [WATCH-003]
    #[test]
    fn ignore_file_itself_is_never_published() {
        let matcher = IgnoreMatcher::from_rules(IgnoreRules::parse("!*.txt\n"));
        assert!(matcher.excludes_rel(IGNORE_FILE_NAME, false));
        assert!(!matcher.excludes_rel("sub/.kinhiveignore", false));
        assert!(!matcher.excludes_rel("sub/x.txt", false));
    }

    /// A changed ignore file is re-read and reported as a rules change.
    #[tokio::test]
    async fn refresh_picks_up_rule_changes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(IGNORE_FILE_NAME);
        tokio::fs::write(&path, "*.log\n").await.expect("write");
        let mut matcher = IgnoreMatcher::load(dir.path()).await;
        assert!(matcher.excludes_rel("x.log", false));

        assert!(!matcher.refresh(dir.path()).await, "unchanged file");

        tokio::fs::write(&path, "*.txt\n").await.expect("rewrite");
        assert!(matcher.refresh(dir.path()).await, "rules changed");
        assert!(!matcher.excludes_rel("x.log", false));
        assert!(matcher.excludes_rel("x.txt", false));

        tokio::fs::remove_file(&path).await.expect("remove");
        assert!(matcher.refresh(dir.path()).await, "file removed");
        assert!(!matcher.excludes_rel("x.txt", false));
    }

    /// The selection file uses gitignore syntax and selects everything it does
    /// not match; a missing file selects every path.
    ///
    /// Spec: specs/watcher-behavior.md § "Ignore Patterns" (WATCH-010)
    #[tokio::test]
    async fn selection_selects_everything_it_does_not_match() {
        let dir = tempfile::tempdir().expect("tempdir");
        let matcher = SelectionMatcher::load(dir.path()).await;
        assert!(
            matcher.selects_rel("anything.bin", false),
            "no selection file selects every path"
        );

        tokio::fs::write(
            dir.path().join(SELECT_FILE_NAME),
            "*.iso\nmedia/\n!media/keep.mkv\n",
        )
        .await
        .expect("write");
        let matcher = SelectionMatcher::load(dir.path()).await;
        assert!(!matcher.selects_rel("big.iso", false));
        assert!(!matcher.selects_rel("deep/nested/big.iso", false));
        assert!(!matcher.selects_rel("media/film.mkv", false));
        assert!(
            !matcher.selects_rel("media/keep.mkv", false),
            "an excluded directory still wins over a negation below it"
        );
        assert!(matcher.selects_rel("notes.txt", false));
    }

    /// The selection file itself is never selected, and a changed file is
    /// re-read as a rules change.
    ///
    /// Spec: specs/watcher-behavior.md § "Ignore Patterns" (WATCH-010)
    #[tokio::test]
    async fn selection_never_selects_its_own_file_and_tracks_changes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(SELECT_FILE_NAME);
        tokio::fs::write(&path, "!*\n").await.expect("write");
        let mut matcher = SelectionMatcher::load(dir.path()).await;

        assert!(
            !matcher.selects_rel(SELECT_FILE_NAME, false),
            "the selection file is local policy and is never mirrored"
        );
        assert!(matcher.selects_rel("x.txt", false));
        assert!(!matcher.refresh(dir.path()).await, "unchanged file");

        tokio::fs::write(&path, "*.bin\n").await.expect("rewrite");
        assert!(matcher.refresh(dir.path()).await, "rules changed");
        assert!(!matcher.selects_rel("x.bin", false));
        assert!(matcher.selects_rel("x.txt", false));

        tokio::fs::remove_file(&path).await.expect("remove");
        assert!(matcher.refresh(dir.path()).await, "file removed");
        assert!(matcher.selects_rel("x.bin", false));
    }

    /// A same-size rewrite that shares the exact same filesystem `mtime` tick
    /// (simulated explicitly by restoring `mtime`, as happens on coarse-tick
    /// filesystems) must still be picked up on `refresh`.
    ///
    /// Spec: specs/watcher-behavior.md § "Ignore Patterns" [WATCH-002]
    #[tokio::test]
    async fn refresh_detects_same_size_rewrite_within_single_mtime_tick() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(IGNORE_FILE_NAME);
        std::fs::write(&path, "*.log\n").expect("write");
        let initial_mtime = std::fs::metadata(&path)
            .expect("meta")
            .modified()
            .expect("mtime");

        let mut matcher = IgnoreMatcher::load(dir.path()).await;
        assert!(matcher.excludes_rel("x.log", false));

        std::fs::write(&path, "*.txt\n").expect("rewrite same size");
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("open");
        file.set_times(std::fs::FileTimes::new().set_modified(initial_mtime))
            .expect("pin mtime to initial tick");
        drop(file);

        assert!(
            matcher.refresh(dir.path()).await,
            "same-size rewrite with identical mtime must still refresh rules"
        );
        assert!(!matcher.excludes_rel("x.log", false));
        assert!(matcher.excludes_rel("x.txt", false));
    }

    /// The selection file carries the same content-addressed freshness rule as
    /// `.kinhiveignore`: a same-size rewrite inside one `mtime` tick must still
    /// be picked up, or a selection change silently fails to re-plan.
    ///
    /// Spec: specs/watcher-behavior.md § "Ignore Patterns" [WATCH-010]
    #[tokio::test]
    async fn selection_refresh_detects_same_size_rewrite_within_single_mtime_tick() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(SELECT_FILE_NAME);
        std::fs::write(&path, "*.log\n").expect("write");
        let initial_mtime = std::fs::metadata(&path)
            .expect("meta")
            .modified()
            .expect("mtime");

        let mut matcher = SelectionMatcher::load(dir.path()).await;
        assert!(!matcher.selects_rel("x.log", false));

        std::fs::write(&path, "*.txt\n").expect("rewrite same size");
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("open");
        file.set_times(std::fs::FileTimes::new().set_modified(initial_mtime))
            .expect("pin mtime to initial tick");
        drop(file);

        assert!(
            matcher.refresh(dir.path()).await,
            "same-size rewrite with identical mtime must still refresh the selection"
        );
        assert!(matcher.selects_rel("x.log", false));
        assert!(!matcher.selects_rel("x.txt", false));
    }
}
