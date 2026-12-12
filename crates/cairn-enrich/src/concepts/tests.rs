use std::fs;
use std::path::Path;

use cairn_core::{Node, NodeCategory, NodeId, NodeKind, Span};

use super::*;

fn golden(name: &str) -> (String, String) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/concepts/golden");
    (
        fs::read_to_string(dir.join(format!("{name}.rs"))).unwrap(),
        dir.join(format!("{name}.golden")).display().to_string(),
    )
}

/// `line concept text-of-that-line`, one per tag.
fn render(source: &str) -> String {
    let lines: Vec<&str> = source.lines().collect();
    let mut out = String::new();
    for tag in tag_source(source).unwrap() {
        let text = lines[tag.span.start as usize - 1].trim();
        out.push_str(&format!(
            "{}-{} {} | {}\n",
            tag.span.start,
            tag.span.end,
            tag.concept.id(),
            text
        ));
    }
    out
}

fn check_golden(name: &str) {
    let (source, path) = golden(name);
    let got = render(&source);
    if std::env::var("CAIRN_UPDATE_GOLDEN").is_ok_and(|v| !v.is_empty() && v != "0") {
        fs::write(&path, &got).unwrap();
    }
    assert_eq!(got, fs::read_to_string(&path).unwrap(), "golden {name}");
}

#[test]
fn golden_features() {
    check_golden("features");
}

#[test]
fn nothing_in_comments_strings_or_lookalikes() {
    let (source, _) = golden("plain");
    assert_eq!(tag_source(&source).unwrap(), []);
    check_golden("plain");
}

#[test]
fn features_file_uses_every_concept() {
    let (source, _) = golden("features");
    let found: std::collections::BTreeSet<_> = tag_source(&source)
        .unwrap()
        .into_iter()
        .map(|t| t.concept)
        .collect();
    let all: std::collections::BTreeSet<_> = Concept::ALL.into_iter().collect();
    assert_eq!(found, all);
}

#[test]
fn each_tag_is_where_its_query_matches() {
    // One feature at a time: only its concept appears.
    let cases: &[(&str, Concept)] = &[
        ("trait T {}", Concept::Trait),
        ("impl T for S {}", Concept::TraitImpl),
        ("impl S {}", Concept::InherentImpl),
        ("struct S<T>(T);", Concept::Generics),
        ("fn f<'a>(x: &'a u8) {}", Concept::Lifetimes),
        ("fn f(x: &'static str) {}", Concept::Lifetimes),
        ("fn f(x: impl Clone) {}", Concept::ImplTrait),
        ("fn f() { matches!(x, _); }", Concept::MacroUse),
        ("fn f(x: &dyn Clone) {}", Concept::DynTrait),
        ("fn f() { let c = move || 1; }", Concept::Closure),
        ("fn f() { vec![1]; }", Concept::MacroUse),
        ("fn f() { let x = a.b()?; }", Concept::TryOperator),
        ("fn f(x: u8) where u8: Clone {}", Concept::TraitBounds),
        ("async fn f() {}", Concept::AsyncFn),
        ("fn f() { a.await; }", Concept::Await),
        ("macro_rules! m { () => {}; }", Concept::MacroDefinition),
        ("fn f() { match x { _ => {} } }", Concept::Match),
        ("fn f() { if let Some(_) = x {} }", Concept::IfLet),
    ];
    for (source, want) in cases {
        let got: Vec<_> = tag_source(source)
            .unwrap()
            .into_iter()
            .map(|t| t.concept)
            .collect();
        assert_eq!(got, [*want], "{source}");
    }
}

#[test]
fn async_closure_and_supertrait_bounds() {
    let concepts = |s: &str| -> Vec<Concept> {
        tag_source(s)
            .unwrap()
            .into_iter()
            .map(|t| t.concept)
            .collect()
    };
    assert_eq!(
        concepts("fn f() { let c = async |x| x; }"),
        [Concept::AsyncFn, Concept::Closure]
    );
    assert_eq!(
        concepts("trait T: Clone { type A: Copy; }"),
        [Concept::Trait, Concept::TraitBounds]
    );
}

#[test]
fn lifetime_only_generics_are_not_type_generics_and_other_lifetimes_are_not_static() {
    let got: Vec<_> = tag_source("fn f<'a>(x: &'a u8) -> &'a u8 { x }")
        .unwrap()
        .into_iter()
        .map(|t| t.concept)
        .collect();
    assert_eq!(got, [Concept::Lifetimes]);
}

#[test]
fn macro_arguments_are_not_parsed() {
    let got = tag_source("fn f() { println!(\"{}\", g()?); }").unwrap();
    assert_eq!(
        got.iter().map(|t| t.concept).collect::<Vec<_>>(),
        [Concept::MacroUse]
    );
}

#[test]
fn broken_source_keeps_the_intact_tags() {
    let got = tag_source("trait Ok1 {}\nfn broken( {{{\n").unwrap();
    assert!(got.iter().any(|t| t.concept == Concept::Trait));
    assert_eq!(tag_source("").unwrap(), []);
}

#[test]
fn every_concept_has_a_two_sentence_hand_written_explanation() {
    let mut ids = std::collections::HashSet::new();
    for concept in Concept::ALL {
        assert!(ids.insert(concept.id()), "duplicate id {}", concept.id());
        let text = concept.explanation();
        assert!(!concept.title().is_empty());
        // Count full stops outside backticks.
        let outside: String = text
            .split('`')
            .enumerate()
            .filter(|(i, _)| i % 2 == 0)
            .map(|(_, s)| s)
            .collect();
        assert_eq!(
            outside.matches('.').count(),
            2,
            "{} needs two sentences: {text}",
            concept.id()
        );
        assert!(text.ends_with('.'), "{}", concept.id());
        assert!(text.len() < 400, "{} is too long", concept.id());
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/concepts/text");
    let mut files: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    let mut want: Vec<String> = Concept::ALL
        .iter()
        .map(|c| format!("{}.md", c.id()))
        .collect();
    want.sort();
    assert_eq!(files, want);
}

fn node(id: &str, file: &str, kind: NodeKind, start: u32, end: u32) -> Node {
    Node {
        id: NodeId::from(id),
        label: id.to_owned(),
        kind,
        file: Some(file.to_owned()),
        span: Some(Span { start, end }),
        signature: None,
        doc: None,
        community: None,
        content_hash: None,
        category: NodeCategory::Code,
        complexity: None,
        summary: None,
    }
}

#[test]
fn tags_go_to_the_narrowest_node() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("a.rs"),
        "struct S;\nimpl S {\n    fn f(&self) -> Option<u8> {\n        g()?;\n        None\n    }\n}\n",
    )
    .unwrap();
    fs::write(dir.path().join("b.py"), "x = 1\n").unwrap();
    let external = node("ext", "a.rs", NodeKind::External, 1, 7);
    let nodes = vec![
        node("file", "a.rs", NodeKind::File, 1, 7),
        node("impl", "a.rs", NodeKind::Impl, 2, 7),
        node("f", "a.rs", NodeKind::Method, 3, 6),
        node("py", "b.py", NodeKind::File, 1, 1),
        node("gone", "missing.rs", NodeKind::Function, 1, 2),
        external,
    ];
    let tags = tag_nodes(&crate::SourceRoots::single(dir.path()), &nodes);
    let of = |id: &str| -> Vec<Concept> {
        tags.get(&NodeId::from(id))
            .map(|v| v.iter().map(|t| t.concept).collect())
            .unwrap_or_default()
    };
    assert_eq!(of("f"), [Concept::TryOperator]);
    assert_eq!(of("impl"), [Concept::InherentImpl]);
    assert!(of("file").is_empty());
    assert!(of("py").is_empty() && of("gone").is_empty() && of("ext").is_empty());
}

#[test]
fn repeated_uses_on_one_line_give_one_tag() {
    for (source, concept) in [
        ("fn f<T: A, U: B>() {}", Concept::TraitBounds),
        ("fn f() { a()?.b()?; }", Concept::TryOperator),
        ("fn f() { foo!(a); bar!(b); }", Concept::MacroUse),
        ("fn f<'a, 'b>() {}", Concept::Lifetimes),
        ("fn f() { x.map(|a| a).filter(|b| *b); }", Concept::Closure),
    ] {
        let n = tag_source(source)
            .unwrap()
            .iter()
            .filter(|t| t.concept == concept)
            .count();
        assert_eq!(n, 1, "{source}");
    }
}

#[test]
fn a_file_node_does_not_steal_tags_from_the_function_with_the_same_span() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("m.rs"), "fn main() {\n    run()?;\n}\n").unwrap();
    let nodes = vec![
        node("m_rs", "m.rs", NodeKind::File, 1, 3),
        node("m_rs_main", "m.rs", NodeKind::Function, 1, 3),
    ];
    let tags = tag_nodes(&crate::SourceRoots::single(dir.path()), &nodes);
    assert_eq!(
        tags.keys().collect::<Vec<_>>(),
        [&NodeId::from("m_rs_main")]
    );
}

#[test]
fn unmatched_nodes_take_no_tags() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("m.rs"),
        "fn f<T: Clone>() {\n    g()?;\n}\n",
    )
    .unwrap();
    let nodes = vec![
        node("file", "m.rs", NodeKind::File, 1, 3),
        node("f", "m.rs", NodeKind::Unknown, 1, 1),
    ];
    let tags = tag_nodes(&crate::SourceRoots::single(dir.path()), &nodes);
    assert_eq!(tags.keys().collect::<Vec<_>>(), [&NodeId::from("file")]);
    assert_eq!(tags[&NodeId::from("file")].len(), 3);
}

#[test]
fn the_notes_fixture_is_tagged_exactly() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/repos/rust-notes");
    let mut out = String::new();
    for file in ["service.rs", "store.rs", "error.rs"] {
        let source = fs::read_to_string(repo.join("src").join(file)).unwrap();
        out.push_str(&format!("== {file}\n{}", render(&source)));
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/concepts/golden/rust-notes.golden");
    if std::env::var("CAIRN_UPDATE_GOLDEN").is_ok_and(|v| !v.is_empty() && v != "0") {
        fs::write(&path, &out).unwrap();
    }
    assert_eq!(out, fs::read_to_string(&path).unwrap());
}
