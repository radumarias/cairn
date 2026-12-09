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
    if std::env::var_os("CAIRN_BLESS").is_some() {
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
        ("fn f(x: &dyn Clone) {}", Concept::DynTrait),
        ("fn f() { let c = move || 1; }", Concept::Closure),
        ("fn f() { vec![1]; }", Concept::MacroUse),
        ("fn f() { let x = a.b()?; }", Concept::TryOperator),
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
    assert_eq!(fs::read_dir(dir).unwrap().count(), Concept::ALL.len());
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
    let mut external = node("ext", "a.rs", NodeKind::External, 1, 7);
    external.kind = NodeKind::External;
    let nodes = vec![
        node("file", "a.rs", NodeKind::File, 1, 7),
        node("impl", "a.rs", NodeKind::Impl, 2, 7),
        node("f", "a.rs", NodeKind::Method, 3, 6),
        node("py", "b.py", NodeKind::File, 1, 1),
        node("gone", "missing.rs", NodeKind::Function, 1, 2),
        external,
    ];
    let tags = tag_nodes(dir.path(), &nodes);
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
fn the_notes_fixture_tags_only_what_it_uses() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/repos/rust-notes");
    let service = fs::read_to_string(repo.join("src/service.rs")).unwrap();
    let tags = tag_source(&service).unwrap();
    let lines: Vec<&str> = service.lines().collect();
    for tag in &tags {
        let text = lines[tag.span.start as usize - 1];
        let needle = match tag.concept {
            Concept::TryOperator => "?",
            Concept::TraitImpl | Concept::InherentImpl => "impl",
            Concept::Generics => "<",
            Concept::TraitBounds => ":",
            Concept::MacroUse => "!",
            Concept::Match => "match",
            Concept::IfLet => "let",
            Concept::Closure => "|",
            _ => "",
        };
        assert!(text.contains(needle), "{:?} on `{text}`", tag.concept);
    }
    assert!(!tags.is_empty());
}
