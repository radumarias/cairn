//! The same commit checked out with LF and with CRLF endings (`core.autocrlf`)
//! gives every node the same `content_hash`, and the same span, kind,
//! signature, doc, summary, complexity and category (#187). The hash is
//! compared across machines: a lead's pin in a plan, an exported progress
//! record, a baked narration.
//!
//! Each fixture repository is copied twice into a temporary directory, once
//! with every line ending written as LF and once as CRLF. The copies are made
//! here, so git's own conversion of the fixtures cannot change what is tested.

use std::fs;
use std::path::{Path, PathBuf};

use cairn_core::Node;
use cairn_enrich::enrich;
use tempfile::TempDir;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn nodes(name: &str) -> Vec<Node> {
    let dir = fixtures().join("graphs").join(name).join("0.9.128");
    let graph =
        cairn_graph::load::load_graph(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    graph.nodes().cloned().collect()
}

/// `text` with every line ending written as `eol`.
fn with_eol(text: &str, eol: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', eol)
}

/// A copy of `src` with every UTF-8 file's line endings written as `eol`.
fn copy_with_eol(src: &Path, dst: &Path, eol: &str) {
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let (from, to) = (entry.path(), dst.join(entry.file_name()));
        if entry.file_type().unwrap().is_dir() {
            fs::create_dir_all(&to).unwrap();
            copy_with_eol(&from, &to, eol);
        } else {
            let bytes = fs::read(&from).unwrap();
            match String::from_utf8(bytes) {
                Ok(text) => fs::write(&to, with_eol(&text, eol)).unwrap(),
                Err(e) => fs::write(&to, e.into_bytes()).unwrap(),
            }
        }
    }
}

fn enriched(name: &str, eol: &str) -> (TempDir, Vec<Node>) {
    let dir = tempfile::tempdir().unwrap();
    copy_with_eol(&fixtures().join("repos").join(name), dir.path(), eol);
    let mut nodes = nodes(name);
    enrich(dir.path(), &mut nodes);
    (dir, nodes)
}

fn assert_same_hashes(name: &str) {
    let (lf_dir, lf) = enriched(name, "\n");
    let (crlf_dir, crlf) = enriched(name, "\r\n");
    // The copies really differ in their bytes.
    let differ = |n: &Node| {
        let file = n.file.as_deref()?;
        let a = fs::read(lf_dir.path().join(file)).ok()?;
        let b = fs::read(crlf_dir.path().join(file)).ok()?;
        Some(a != b)
    };
    assert!(
        crlf.iter().any(|n| differ(n) == Some(true)),
        "{name}: the CRLF copy has CRLF endings"
    );
    let hashed = lf.iter().filter(|n| n.content_hash.is_some()).count();
    assert!(hashed > 5, "{name}: only {hashed} nodes have a hash");
    assert_eq!(lf.len(), crlf.len());
    for (a, b) in lf.iter().zip(&crlf) {
        assert_eq!(a.id, b.id);
        assert_eq!(
            (
                a.kind,
                a.span,
                &a.content_hash,
                &a.signature,
                &a.doc,
                &a.summary,
                a.complexity,
                a.category,
            ),
            (
                b.kind,
                b.span,
                &b.content_hash,
                &b.signature,
                &b.doc,
                &b.summary,
                b.complexity,
                b.category,
            ),
            "{name}: node {} differs between LF and CRLF",
            a.id.as_str()
        );
    }
}

#[test]
fn rust_notes_hashes_the_same_with_lf_and_crlf() {
    assert_same_hashes("rust-notes");
}

#[test]
fn py_inventory_hashes_the_same_with_lf_and_crlf() {
    assert_same_hashes("py-inventory");
}

#[test]
fn ts_shapes_hashes_the_same_with_lf_and_crlf() {
    assert_same_hashes("ts-shapes");
}

/// An LF checkout keeps the hashes enrichment gave before CRLF was read as LF,
/// so pins, progress and baked narrations stored from one stay current.
#[test]
fn lf_hashes_match_the_golden_file() {
    let (_dir, lf) = enriched("rust-notes", "\n");
    let golden: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/rust-notes.expected.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let golden = golden["nodes"].as_array().unwrap();
    assert_eq!(golden.len(), lf.len());
    for (g, n) in golden.iter().zip(&lf) {
        assert_eq!(g["id"].as_str(), Some(n.id.as_str()));
        assert_eq!(g["content_hash"].as_str(), n.content_hash.as_deref());
    }
}
