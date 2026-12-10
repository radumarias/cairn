//! Enrichment on awkward input: broken files, missing files, paths that leave
//! the repository, languages not implemented yet, and loose matches.

mod support;

use std::fs;

use cairn_core::NodeKind;
use cairn_enrich::{Enricher, MAX_FILE_BYTES, MatchRule, OutlineError, UnmatchedReason, enrich};
use support::node;
use tempfile::TempDir;

fn repo(files: &[(&str, &str)]) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    dir
}

const GOOD: &str = "\
/// A thing.
pub struct Thing {
    x: u32,
}

impl Thing {
    pub fn get(&self) -> u32 {
        self.x
    }
}

fn tail() {}
";

#[test]
fn truncated_files_do_not_panic_and_keep_what_parsed() {
    for cut in 0..=GOOD.len() {
        let dir = repo(&[("src/a.rs", &GOOD[..cut])]);
        let mut nodes = vec![
            node("a", "a.rs", Some("src/a.rs"), Some(1)),
            node("thing", "Thing", Some("src/a.rs"), Some(2)),
            node("get", ".get()", Some("src/a.rs"), Some(7)),
            node("tail", "tail()", Some("src/a.rs"), Some(12)),
        ];
        let report = enrich(dir.path(), &mut nodes);
        assert_eq!(report.code_nodes, 4);
        assert_eq!(report.matched + report.unmatched.len(), 4);
        assert_eq!(nodes[0].kind, NodeKind::File, "cut at {cut}");
        for n in &nodes {
            if let Some(s) = n.span {
                assert!(1 <= s.start && s.start <= s.end, "cut at {cut}: {n:?}");
            }
        }
    }
}

#[test]
fn broken_files_do_not_panic() {
    let broken = [
        "fn a( {\n}\nstruct S;\n",
        "impl for {}\nimpl<T Foo<T> {\n fn x(&self) {}\n",
        "}}}}}}\nfn after() {}\n",
        "#[test]\n",
        "/// doc with no item",
        "/**",
        "macro_rules! m { ($x:expr) => { $x ",
        "\u{feff}fn bom() {}\n",
        "fn \u{1F600}() {}\n",
        "\0\0\0fn nul() {}\n",
    ];
    for (i, text) in broken.iter().enumerate() {
        let dir = repo(&[("b.rs", text)]);
        let mut nodes = vec![
            node("f", "b.rs", Some("b.rs"), Some(1)),
            node("x", "x", Some("b.rs"), Some(1)),
            node("y", "y", Some("b.rs"), Some(3)),
            node("far", "far", Some("b.rs"), Some(10_000)),
            node("max", "max", Some("b.rs"), Some(u32::MAX)),
        ];
        let report = enrich(dir.path(), &mut nodes);
        assert_eq!(report.code_nodes, 5, "case {i}");
        assert_eq!(nodes[0].kind, NodeKind::File, "case {i}");
    }
    // Items before and after the broken part are still found.
    let dir = repo(&[("b.rs", "fn before() {}\nfn broken( {\n}\nstruct After;\n")]);
    let mut nodes = vec![node("b", "before()", Some("b.rs"), Some(1))];
    enrich(dir.path(), &mut nodes);
    assert_eq!(nodes[0].kind, NodeKind::Function);
}

#[test]
fn invalid_utf8_is_read_lossily() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("u.rs"),
        b"fn ok() {}\nconst S: &str = \"\xff\xfe\";\n",
    )
    .unwrap();
    let mut nodes = vec![
        node("ok", "ok()", Some("u.rs"), Some(1)),
        node("s", "S", Some("u.rs"), Some(2)),
    ];
    let report = enrich(dir.path(), &mut nodes);
    assert_eq!(report.matched, 2);
    assert_eq!(nodes[1].kind, NodeKind::Const);
}

#[test]
fn missing_and_escaping_paths_are_reported_not_read() {
    let outside = repo(&[("secret.rs", "fn secret() {}\n")]);
    let dir = repo(&[("src/a.rs", "fn a() {}\n")]);
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        outside.path().join("secret.rs"),
        dir.path().join("src/link.rs"),
    )
    .unwrap();
    let escape = format!(
        "../{}/secret.rs",
        outside.path().file_name().unwrap().to_string_lossy()
    );
    let absolute = outside
        .path()
        .join("secret.rs")
        .to_string_lossy()
        .into_owned();
    let mut nodes = vec![
        node("gone", "gone()", Some("src/gone.rs"), Some(1)),
        node("dotdot", "secret()", Some(&escape), Some(1)),
        node("abs", "secret()", Some(&absolute), Some(1)),
        node("dir", "src", Some("src/"), Some(1)),
        node("empty", "x", Some(""), Some(1)),
    ];
    #[cfg(unix)]
    nodes.push(node("link", "secret()", Some("src/link.rs"), Some(1)));
    let report = enrich(dir.path(), &mut nodes);
    assert_eq!(report.matched, 0);
    let reason = |id: &str| {
        report
            .unmatched
            .iter()
            .find(|u| u.id.as_str() == id)
            .map(|u| u.reason.clone())
    };
    assert_eq!(reason("gone"), Some(UnmatchedReason::Missing));
    assert_eq!(reason("dotdot"), Some(UnmatchedReason::OutsideRepo));
    assert_eq!(reason("abs"), Some(UnmatchedReason::OutsideRepo));
    #[cfg(unix)]
    assert_eq!(reason("link"), Some(UnmatchedReason::OutsideRepo));
    // `src/` and `` have no `.rs` extension, so they are not code.
    assert_eq!(report.skipped, 2);
    assert!(
        nodes
            .iter()
            .all(|n| n.kind == NodeKind::Unknown && n.content_hash.is_none())
    );
}

#[test]
fn a_missing_repository_reports_every_node() {
    let mut nodes = vec![node("a", "a()", Some("a.rs"), Some(1))];
    let report = enrich(std::path::Path::new("/definitely/not/here"), &mut nodes);
    assert_eq!(report.unmatched.len(), 1);
    assert!(matches!(
        report.unmatched[0].reason,
        UnmatchedReason::Unreadable(_)
    ));
}

#[test]
fn files_over_the_limit_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let big = vec![b' '; usize::try_from(MAX_FILE_BYTES).unwrap() + 1];
    fs::write(dir.path().join("big.rs"), big).unwrap();
    let mut nodes = vec![node("b", "big.rs", Some("big.rs"), Some(1))];
    let report = enrich(dir.path(), &mut nodes);
    assert_eq!(report.unmatched[0].reason, UnmatchedReason::TooLarge);
}

#[test]
fn languages_not_implemented_are_code_but_unmatched() {
    let dir = repo(&[
        ("app.py", "def f():\n    pass\n"),
        ("web/a.ts", "export function g() {}\n"),
    ]);
    let mut nodes = vec![
        node("py", "f()", Some("app.py"), Some(1)),
        node("ts", "g()", Some("web/a.ts"), Some(1)),
        node("md", "README", Some("README.md"), Some(1)),
    ];
    let report = enrich(dir.path(), &mut nodes);
    assert_eq!(report.code_nodes, 2);
    assert_eq!(report.skipped, 1);
    let reasons: Vec<_> = report.unmatched.iter().map(|u| u.reason.clone()).collect();
    assert_eq!(
        reasons,
        [
            UnmatchedReason::Outline(OutlineError::NotImplemented("python")),
            UnmatchedReason::Outline(OutlineError::NotImplemented("typescript")),
        ]
    );
}

#[test]
fn loose_rules_are_used_and_counted() {
    let dir = repo(&[("a.rs", GOOD)]);
    let mut nodes = vec![
        // Line off by a lot, name unique: name only.
        node("tail", "tail()", Some("a.rs"), Some(3)),
        // No line at all: name only.
        node("thing", "Thing", Some("a.rs"), None),
        // A label spelling no rule knows, at the line of `get`: line only.
        node("get", "Thing#get", Some("a.rs"), Some(7)),
        // Neither the name nor the line: unmatched.
        node("none", "nothing", Some("a.rs"), Some(4)),
    ];
    let report = enrich(dir.path(), &mut nodes);
    assert_eq!(nodes[0].kind, NodeKind::Function);
    assert_eq!(nodes[0].span.map(|s| s.start), Some(12));
    assert_eq!(nodes[1].kind, NodeKind::Struct);
    assert_eq!(nodes[2].kind, NodeKind::Method);
    assert_eq!(nodes[3].kind, NodeKind::Unknown);
    assert_eq!(report.rules.get(&MatchRule::NameOnly), Some(&2));
    assert_eq!(report.rules.get(&MatchRule::LineOnly), Some(&1));
    assert_eq!(report.unmatched[0].reason, UnmatchedReason::NoSymbol);
}

#[test]
fn repeated_names_without_a_line_are_ambiguous() {
    let dir = repo(&[(
        "a.rs",
        "trait T { fn go(&self); }\nimpl T for () { fn go(&self) {} }\n",
    )]);
    let mut nodes = vec![
        node("go", ".go()", Some("a.rs"), None),
        node("go2", ".go()", Some("a.rs"), Some(2)),
    ];
    let report = enrich(dir.path(), &mut nodes);
    assert_eq!(report.unmatched.len(), 1);
    assert_eq!(report.unmatched[0].reason, UnmatchedReason::Ambiguous(2));
    assert_eq!(nodes[1].kind, NodeKind::Method);
    assert_eq!(nodes[1].span.map(|s| s.start), Some(2));
}

#[test]
fn content_hash_follows_the_span_text_only() {
    let before = "fn a() {\n    1;\n}\n\nfn b() {}\n";
    let after = "fn a() {\n    1;\n}\n\nfn b() { 2; }\n";
    let hashes = |text: &str| {
        let dir = repo(&[("x.rs", text)]);
        let mut nodes = vec![
            node("a", "a()", Some("x.rs"), Some(1)),
            node("b", "b()", Some("x.rs"), Some(5)),
        ];
        enrich(dir.path(), &mut nodes);
        (
            nodes[0].content_hash.clone().unwrap(),
            nodes[1].content_hash.clone().unwrap(),
        )
    };
    let (a1, b1) = hashes(before);
    let (a2, b2) = hashes(after);
    assert_eq!(a1, a2);
    assert_ne!(b1, b2);
}

#[test]
fn the_cache_reparses_only_changed_files_and_forgets_old_entries() {
    let dir = repo(&[("a.rs", "fn a() {}\n"), ("b.rs", "fn b() {}\n")]);
    let nodes = || {
        vec![
            node("a", "a()", Some("a.rs"), Some(1)),
            node("b", "b()", Some("b.rs"), Some(1)),
        ]
    };
    let enricher = Enricher::new();
    let r = enricher.enrich(dir.path(), &mut nodes());
    assert_eq!((r.files_parsed, r.files_cached), (2, 0));
    fs::write(dir.path().join("b.rs"), "fn b() { 1; }\n").unwrap();
    let r = enricher.enrich(dir.path(), &mut nodes());
    assert_eq!((r.files_parsed, r.files_cached), (1, 1));
    fs::write(dir.path().join("b.rs"), "fn b() {}\n").unwrap();
    let r = enricher.enrich(dir.path(), &mut nodes());
    assert_eq!(
        (r.files_parsed, r.files_cached),
        (1, 1),
        "the old entry was dropped"
    );
}

#[test]
fn a_label_for_a_type_never_lands_on_an_unrelated_item() {
    // Struct `Foo` lives in another file; here only its impl blocks do.
    let dir = repo(&[(
        "a.rs",
        "impl Foo {\n    fn a() {}\n}\n\nfn bar() {}\n\nimpl Foo {\n    fn b() {}\n}\n",
    )]);
    let mut nodes = vec![node("foo", "Foo", Some("a.rs"), Some(5))];
    let report = enrich(dir.path(), &mut nodes);
    assert_eq!(nodes[0].kind, NodeKind::Impl);
    assert_eq!(nodes[0].span.map(|s| s.start), Some(7));
    assert_eq!(report.rules.get(&MatchRule::NameNearest), Some(&1));
}

#[test]
fn impl_labels_match_only_impl_blocks() {
    let src = "pub struct MemoryStore;\npub trait Store {}\nimpl MemoryStore {}\nimpl Store for MemoryStore {}\n";
    let dir = repo(&[("a.rs", src)]);
    let mut nodes = vec![
        node("a", "impl Store for MemoryStore", Some("a.rs"), None),
        node("b", "impl MemoryStore", Some("a.rs"), None),
        node("c", "impl MemoryStore", Some("a.rs"), Some(1)),
        node("d", "MemoryStore", Some("a.rs"), None),
        node("e", "MemoryStore", Some("a.rs"), Some(4)),
    ];
    let report = enrich(dir.path(), &mut nodes);
    assert!(report.unmatched.is_empty(), "{:?}", report.unmatched);
    let sig = |i: usize| nodes[i].signature.clone().unwrap();
    assert_eq!(sig(0), "impl Store for MemoryStore");
    assert_eq!(sig(1), "impl MemoryStore");
    assert_eq!(sig(2), "impl MemoryStore");
    assert_eq!(sig(3), "pub struct MemoryStore");
    // The line points at the trait impl, and the line leads.
    assert_eq!(sig(4), "impl Store for MemoryStore");
}

#[test]
fn a_trailing_comment_does_not_join_the_next_item() {
    let dir = repo(&[(
        "a.rs",
        "pub struct Foo; // marker type\nimpl Foo {\n    fn a() {}\n}\nfn x() {} // c\nfn y() {}\n",
    )]);
    let mut nodes = vec![
        node("foo", "Foo", Some("a.rs"), Some(1)),
        node("x", "x_renamed", Some("a.rs"), Some(5)),
    ];
    let report = enrich(dir.path(), &mut nodes);
    assert_eq!(nodes[0].kind, NodeKind::Struct);
    assert_eq!(nodes[1].signature.as_deref(), Some("fn x()"));
    assert_eq!(report.rules.get(&MatchRule::LineOnly), Some(&1));
}

#[test]
fn generic_qualified_labels_match_by_name() {
    let dir = repo(&[(
        "a.rs",
        "struct NoteService<S>(S);\nimpl<S> NoteService<S> {\n    fn create(&self) {}\n}\n",
    )]);
    let mut nodes = vec![node("c", "NoteService<S>::create", Some("a.rs"), Some(1))];
    let report = enrich(dir.path(), &mut nodes);
    assert_eq!(nodes[0].kind, NodeKind::Method);
    assert_eq!(report.rules.get(&MatchRule::NameOnly), Some(&1));
}

#[test]
fn a_node_that_stops_matching_is_reset() {
    let dir = repo(&[("a.rs", "/// Doc.\nfn a() {}\n")]);
    let mut nodes = vec![node("a", "a()", Some("a.rs"), Some(2))];
    let enricher = Enricher::new();
    enricher.enrich(dir.path(), &mut nodes);
    assert_eq!(nodes[0].kind, NodeKind::Function);
    fs::remove_file(dir.path().join("a.rs")).unwrap();
    let report = enricher.enrich(dir.path(), &mut nodes);
    assert_eq!(report.unmatched[0].reason, UnmatchedReason::Missing);
    let n = &nodes[0];
    assert_eq!(n.kind, NodeKind::Unknown);
    assert_eq!(n.span.map(|s| (s.start, s.end)), Some((2, 2)));
    assert_eq!(
        (&n.signature, &n.doc, &n.content_hash),
        (&None, &None, &None)
    );
}

#[test]
fn counts_do_not_depend_on_scheduling() {
    let files: Vec<(String, &str)> = (0..64)
        .map(|i| (format!("f{i}.rs"), "fn a() {}\n"))
        .collect();
    let refs: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), *t)).collect();
    let dir = repo(&refs);
    for _ in 0..20 {
        let mut nodes: Vec<_> = files
            .iter()
            .map(|(p, _)| node(p, "a()", Some(p), Some(1)))
            .collect();
        let report = enrich(dir.path(), &mut nodes);
        assert_eq!((report.files_parsed, report.files_cached), (1, 63));
    }
}

#[test]
fn dot_slash_paths_are_inside_the_repository() {
    let dir = repo(&[("a.rs", "fn a() {}\n")]);
    let mut nodes = vec![
        node("f", "./a.rs", Some("./a.rs"), Some(1)),
        node("a", "a()", Some("./a.rs"), Some(1)),
    ];
    let report = enrich(dir.path(), &mut nodes);
    assert_eq!(report.matched, 2, "{:?}", report.unmatched);
    assert_eq!(nodes[0].kind, NodeKind::File);
}

#[cfg(unix)]
#[test]
fn special_files_are_not_opened() {
    let dir = repo(&[]);
    let fifo = dir.path().join("gen.rs");
    let made = std::process::Command::new("mkfifo").arg(&fifo).status();
    if !made.is_ok_and(|s| s.success()) {
        eprintln!("mkfifo is not available; skipping");
        return;
    }
    let mut nodes = vec![node("g", "gen.rs", Some("gen.rs"), Some(1))];
    let report = enrich(dir.path(), &mut nodes);
    assert!(matches!(
        report.unmatched[0].reason,
        UnmatchedReason::Unreadable(_)
    ));
}

#[test]
fn enum_variants_lose_ties_to_the_enum_and_to_types_of_the_same_name() {
    let dir = repo(&[(
        "src/a.rs",
        "pub enum Foo { Foo, Bar }\n\npub enum Shape {\n    Circle(Circle),\n}\n\npub struct Circle;\n",
    )]);
    let mut nodes = vec![
        node("foo", "Foo", Some("src/a.rs"), Some(1)),
        node("bar", "Bar", Some("src/a.rs"), Some(1)),
        node("circle", "Circle", Some("src/a.rs"), None),
        node("variant", "Circle", Some("src/a.rs"), Some(4)),
    ];
    let report = enrich(dir.path(), &mut nodes);
    assert!(report.unmatched.is_empty(), "{:#?}", report.unmatched);
    let kinds: Vec<_> = nodes.iter().map(|n| n.kind).collect();
    assert_eq!(
        kinds,
        [
            NodeKind::Enum,
            NodeKind::Variant,
            NodeKind::Struct,
            NodeKind::Variant
        ]
    );
    assert_eq!(nodes[0].signature.as_deref(), Some("pub enum Foo"));
}

/// graphify labels a nested file with a path suffix (`load/mod.rs`): that node
/// is the file, in code and in other files alike; a label that only ends like
/// the path is not.
#[test]
fn nested_files_labelled_with_a_path_suffix_are_files() {
    let dir = repo(&[
        ("g/src/load/mod.rs", "pub fn load_graph() {}\n\n\n"),
        ("docs/plan/PLAN.md", "# Plan\n"),
    ]);
    let mut nodes = vec![
        node("file", "load/mod.rs", Some("g/src/load/mod.rs"), Some(1)),
        node("f", "load_graph()", Some("g/src/load/mod.rs"), Some(1)),
        node("decoy", "ad/mod.rs", Some("g/src/load/mod.rs"), Some(3)),
        node("doc", "plan/PLAN.md", Some("docs/plan/PLAN.md"), Some(1)),
    ];
    let report = enrich(dir.path(), &mut nodes);
    let kinds: Vec<_> = nodes.iter().map(|n| n.kind).collect();
    assert_eq!(
        kinds,
        [
            NodeKind::File,
            NodeKind::Function,
            NodeKind::Unknown,
            NodeKind::File
        ]
    );
    assert_eq!(nodes[0].span.map(|s| (s.start, s.end)), Some((1, 3)));
    assert_eq!(report.rules.get(&MatchRule::File), Some(&1));
}

#[test]
fn line_only_fallback_prefers_the_enum_to_its_variants() {
    let dir = repo(&[("src/a.rs", "pub enum Foo { A, B }\n")]);
    let mut nodes = vec![node("x", "Unrelated", Some("src/a.rs"), Some(1))];
    let report = enrich(dir.path(), &mut nodes);
    assert!(report.unmatched.is_empty(), "{:#?}", report.unmatched);
    assert_eq!(nodes[0].kind, NodeKind::Enum);
    assert_eq!(report.rules.get(&MatchRule::LineOnly), Some(&1));
}
