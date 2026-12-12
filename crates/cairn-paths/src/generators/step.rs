//! Shared pieces of a step: ids, source spans, reading time, wording.

use cairn_core::{Node, NodeId, SourceSpan, Span};
use cairn_graph::load::Graph;

/// No single step is estimated at more than this many minutes.
pub const MAX_STEP_MINUTES: u32 = 15;

/// How many lines of code a reader gets through in a minute, with the lesson
/// beside them. Code is read slower than prose; 40 lines is a careful pace.
const LINES_PER_MINUTE: u32 = 40;

/// The reading time of `lines` lines of code with their lesson: one minute
/// for the lesson, one more for every [`LINES_PER_MINUTE`] lines, capped at
/// [`MAX_STEP_MINUTES`].
pub fn minutes_for_lines(lines: u32) -> u32 {
    (1 + lines / LINES_PER_MINUTE).min(MAX_STEP_MINUTES)
}

/// The step id for `subject` on the path `path`.
pub(super) fn step_id(path: &str, subject: &str) -> String {
    format!("{path}/{subject}")
}

/// The code a node covers. `None` for a node with no file or no line.
pub(super) fn source_of(node: &Node) -> Option<SourceSpan> {
    let file = node.file.clone()?;
    let span = node.span?;
    Some(SourceSpan {
        file,
        span: well_formed(span),
    })
}

/// The span with `1 <= start <= end`, whatever the input held.
pub(super) fn well_formed(span: Span) -> Span {
    let start = span.start.max(1);
    Span {
        start,
        end: span.end.max(start),
    }
}

/// How many lines a span covers.
pub(super) fn lines(span: Span) -> u32 {
    let s = well_formed(span);
    s.end - s.start + 1
}

/// Whether a node is test code: a test, or in a test file. The file is
/// classified from its path inside its repository
/// ([`Graph::file_in_repo`]), so this holds before enrichment too, and in a
/// system a member named `tests` is not all tests.
pub(super) fn is_test(graph: &Graph, node: &Node) -> bool {
    crate::entry::is_test_node(graph, node)
}

/// Files larger than this are not read to count their lines.
const MAX_COUNTED_BYTES: u64 = 10 * 1024 * 1024;

/// The roots of [`cairn_graph::load::SourceRoots`], each canonical, for
/// [`count_lines`]. A root that cannot be canonicalised, and a member whose
/// name breaks [`cairn_graph::engine::is_member_name`], is left out: none of
/// its files is read.
pub(super) struct CanonicalRoots {
    system: bool,
    roots: Vec<(String, std::path::PathBuf)>,
}

impl CanonicalRoots {
    pub(super) fn new(roots: &cairn_graph::load::SourceRoots) -> Self {
        CanonicalRoots {
            system: roots.is_system(),
            roots: roots
                .roots()
                .into_iter()
                .filter(|(name, _)| name.is_none_or(cairn_graph::engine::is_member_name))
                .filter_map(|(name, root)| {
                    Some((name.unwrap_or("").to_owned(), root.canonicalize().ok()?))
                })
                .collect(),
        }
    }

    /// The canonical root of `file`'s repository and the path inside it:
    /// for a system, the root of the member its first segment names.
    pub(super) fn locate<'f>(&self, file: &'f str) -> Option<(&std::path::Path, &'f str)> {
        if !self.system {
            return self.roots.first().map(|(_, root)| (root.as_path(), file));
        }
        let (name, rest) = file.split_once('/')?;
        self.roots
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, root)| (root.as_path(), rest))
    }
}

/// How many lines the file at `file` under `root` has, counting a last line
/// with no line break. `root` must be canonical: the root of the file's own
/// repository, with `file` the path inside it ([`CanonicalRoots::locate`]).
/// `None` when the path is not a plain relative path with `/` separators
/// inside `root` (absolute, `..`, a backslash, a link that leads out), or the
/// file cannot be read or is too large.
pub(super) fn count_lines(root: &std::path::Path, file: &str) -> Option<u32> {
    if file.is_empty() || file.starts_with('/') || file.contains(['\\', '\0']) {
        return None;
    }
    let mut path = root.to_path_buf();
    for part in file.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            p => path.push(p),
        }
    }
    let path = path.canonicalize().ok()?;
    if !path.starts_with(root) || !path.is_file() {
        return None;
    }
    if path.metadata().ok()?.len() > MAX_COUNTED_BYTES {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    let breaks = bytes.iter().filter(|&&b| b == b'\n').count();
    let tail = usize::from(bytes.last().is_some_and(|&b| b != b'\n'));
    u32::try_from(breaks + tail).ok()
}

/// A name for a node in prose: its label without a trailing `()`.
pub(super) fn name(node: &Node) -> &str {
    node.label.strip_suffix("()").unwrap_or(&node.label)
}

/// `a`, `a and b`, `a, b and c`, or `a, b, c and n more` past four.
pub(super) fn list(items: &[String]) -> String {
    const SHOWN: usize = 3;
    match items {
        [] => String::new(),
        [one] => one.clone(),
        _ if items.len() > SHOWN + 1 => format!(
            "{} and {} more",
            items[..SHOWN].join(", "),
            items.len() - SHOWN
        ),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// Why a step stands where it does, as a clause: `<verb> a and b, shown
/// before it`, then `in a cycle with c, read together` when it is in one, or
/// `alone` when neither applies.
pub(super) fn placement(verb: &str, deps: &[String], cycle: &[String], alone: &str) -> String {
    let mut parts = Vec::new();
    if !deps.is_empty() {
        parts.push(format!("{verb} {}, shown before it", list(deps)));
    }
    if !cycle.is_empty() {
        parts.push(format!("in a cycle with {}, read together", list(cycle)));
    }
    if parts.is_empty() {
        alone.to_owned()
    } else {
        parts.join("; ")
    }
}

/// The ids of `ids`, as owned node ids, with duplicates removed, order kept.
pub(super) fn dedup(ids: Vec<NodeId>) -> Vec<NodeId> {
    let mut seen = std::collections::HashSet::new();
    ids.into_iter().filter(|i| seen.insert(i.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_grow_with_lines_and_stop() {
        assert_eq!(minutes_for_lines(0), 1);
        assert_eq!(minutes_for_lines(39), 1);
        assert_eq!(minutes_for_lines(40), 2);
        assert_eq!(minutes_for_lines(10_000), MAX_STEP_MINUTES);
    }

    #[test]
    fn lists_read_as_prose() {
        let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        assert_eq!(list(&s(&[])), "");
        assert_eq!(list(&s(&["a"])), "a");
        assert_eq!(list(&s(&["a", "b"])), "a and b");
        assert_eq!(list(&s(&["a", "b", "c", "d"])), "a, b, c and d");
        assert_eq!(list(&s(&["a", "b", "c", "d", "e"])), "a, b, c and 2 more");
    }

    #[test]
    fn placement_never_contradicts_itself() {
        let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        assert_eq!(placement("uses", &[], &[], "first"), "first");
        assert_eq!(
            placement("uses", &s(&["a"]), &[], "first"),
            "uses a, shown before it"
        );
        assert_eq!(
            placement("uses", &[], &s(&["b"]), "first"),
            "in a cycle with b, read together"
        );
        assert_eq!(
            placement("uses", &s(&["a"]), &s(&["b"]), "first"),
            "uses a, shown before it; in a cycle with b, read together"
        );
    }

    #[test]
    fn test_code_is_known_from_its_path() {
        use cairn_core::{NodeCategory, NodeKind};
        let g = cairn_graph::load::parse_graph(
            br#"{"graph": {"schema_version": 1}, "nodes": [], "links": []}"#,
        )
        .unwrap();
        let is_test = |n: &Node| is_test(&g, n);
        let node = |file: &str| Node {
            id: NodeId::new("n"),
            label: "helper()".into(),
            kind: NodeKind::Unknown,
            file: Some(file.into()),
            span: None,
            signature: None,
            doc: None,
            community: None,
            content_hash: None,
            category: NodeCategory::Code,
            complexity: None,
            summary: None,
        };
        assert!(is_test(&node("tests/helpers.py")));
        assert!(is_test(&node("src/foo.test.ts")));
        assert!(!is_test(&node("src/store.rs")));
    }

    #[test]
    fn lines_are_counted_inside_the_root_only() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        std::fs::create_dir_all(root.join("src")).unwrap();
        let root = root.canonicalize().unwrap();
        std::fs::write(root.join("src/a.rs"), "one\ntwo\nthree").unwrap();
        std::fs::write(root.join("src/b.rs"), "one\ntwo\n").unwrap();
        let outside = root.parent().unwrap().join("secret.txt");
        std::fs::write(&outside, "x\n").unwrap();
        assert_eq!(count_lines(&root, "src/a.rs"), Some(3));
        assert_eq!(count_lines(&root, "./src//b.rs"), Some(2));
        assert_eq!(count_lines(&root, "src/missing.rs"), None);
        assert_eq!(count_lines(&root, "../secret.txt"), None);
        assert_eq!(count_lines(&root, "/etc/passwd"), None);
        assert_eq!(count_lines(&root, "src"), None);
        #[cfg(any(unix, windows))]
        {
            #[cfg(unix)]
            use std::os::unix::fs::symlink as symlink_file;
            // Windows: creating a link needs Developer Mode or an
            // administrator, which CI runners have.
            #[cfg(windows)]
            use std::os::windows::fs::symlink_file;
            symlink_file(&outside, root.join("link")).unwrap();
            assert_eq!(count_lines(&root, "link"), None);
        }
    }

    #[test]
    fn lines_are_counted_under_the_root_of_each_member() {
        let dir = tempfile::tempdir().unwrap();
        // The members' directories are not called by their member names.
        let core = dir.path().join("notes-core");
        let cli = dir.path().join("notes-cli");
        std::fs::create_dir_all(core.join("src")).unwrap();
        std::fs::create_dir_all(cli.join("src")).unwrap();
        std::fs::write(core.join("src/lib.rs"), "a\nb\nc\n").unwrap();
        std::fs::write(cli.join("src/main.rs"), "a\n").unwrap();
        let roots = CanonicalRoots::new(&cairn_graph::load::SourceRoots::system([
            ("core", &core),
            ("cli", &cli),
            ("Bad", &core),
        ]));
        let count = |f: &str| {
            let (root, rest) = roots.locate(f)?;
            count_lines(root, rest)
        };
        assert_eq!(count("core/src/lib.rs"), Some(3));
        assert_eq!(count("cli/src/main.rs"), Some(1));
        // One member's file is not counted under the other's name.
        assert_eq!(count("core/src/main.rs"), None);
        assert_eq!(count("core/../notes-cli/src/main.rs"), None);
        // No member, or a name that breaks `is_member_name`.
        assert_eq!(count("notes-core/src/lib.rs"), None);
        assert_eq!(count("src/lib.rs"), None);
        assert_eq!(count("Bad/src/lib.rs"), None);
        #[cfg(any(unix, windows))]
        {
            #[cfg(unix)]
            use std::os::unix::fs::symlink as symlink_file;
            // Windows: creating a link needs Developer Mode or an
            // administrator, which CI runners have.
            #[cfg(windows)]
            use std::os::windows::fs::symlink_file;
            symlink_file(cli.join("src/main.rs"), core.join("src/linked.rs")).unwrap();
            assert_eq!(count("core/src/linked.rs"), None);
        }
        // One repository: the file is the path under its one root.
        let single = CanonicalRoots::new(&cairn_graph::load::SourceRoots::single(&core));
        let (root, rest) = single.locate("src/lib.rs").unwrap();
        assert_eq!(count_lines(root, rest), Some(3));
    }

    #[test]
    fn spans_are_made_well_formed() {
        assert_eq!(
            well_formed(Span { start: 0, end: 0 }),
            Span { start: 1, end: 1 }
        );
        assert_eq!(
            well_formed(Span { start: 5, end: 2 }),
            Span { start: 5, end: 5 }
        );
        assert_eq!(lines(Span { start: 3, end: 7 }), 5);
    }
}
