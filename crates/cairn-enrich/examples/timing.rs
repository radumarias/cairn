//! Times enrichment on a Rust source tree.
//!
//! ```text
//! cargo run --release -p cairn-enrich --example timing -- <dir>
//! ```
//!
//! With no graphify graph at hand, the nodes are made the way graphify shapes
//! them: one per `.rs` file (label = file name, line 1) and one per definition
//! (label = its first name, line = its first line). Building the nodes is not
//! timed; the cold run parses every file, the warm run hits the cache.

use std::path::{Path, PathBuf};
use std::time::Instant;

use cairn_core::{Node, NodeCategory, NodeId, NodeKind, Span};
use cairn_enrich::SourceRoots;
use cairn_enrich::{Enricher, Language, lang::rust::Rust};

fn main() {
    let root = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    let mut files = Vec::new();
    collect(&root, &root, &mut files);
    files.sort();

    let mut nodes = Vec::new();
    let mut bytes = 0usize;
    for rel in &files {
        let Ok(text) = std::fs::read_to_string(root.join(rel)) else {
            continue;
        };
        bytes += text.len();
        let base = rel.rsplit('/').next().unwrap_or(rel);
        nodes.push(node(rel.clone(), base, rel, 1));
        if let Ok(outline) = Rust.outline(&text) {
            for (i, s) in outline.symbols.iter().enumerate() {
                if let Some(name) = s.names.first() {
                    nodes.push(node(format!("{rel}#{i}"), name, rel, s.span.start));
                }
            }
        }
    }

    let enricher = Enricher::new();
    for run in ["cold", "warm"] {
        let mut work = nodes.clone();
        let t = Instant::now();
        let report = enricher.enrich(&SourceRoots::single(&root), &mut work);
        let took = t.elapsed();
        println!(
            "{run}: {} files ({:.1} MiB), {} nodes, {} matched ({:.2}%), {} parsed, {} cached, {:.2?}",
            files.len(),
            bytes as f64 / (1024.0 * 1024.0),
            report.code_nodes,
            report.matched,
            report.coverage() * 100.0,
            report.files_parsed,
            report.files_cached,
            took,
        );
        if run == "cold" {
            println!("  rules: {:?}", report.rules);
        }
    }
}

fn node(id: String, label: &str, file: &str, line: u32) -> Node {
    Node {
        id: NodeId::new(id),
        label: label.to_owned(),
        kind: NodeKind::Unknown,
        file: Some(file.to_owned()),
        span: Some(Span {
            start: line,
            end: line,
        }),
        signature: None,
        doc: None,
        community: None,
        content_hash: None,
        category: NodeCategory::default(),
        complexity: None,
        summary: None,
    }
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(ty) = entry.file_type() else { continue };
        let name = entry.file_name();
        if ty.is_dir() && name != "target" && name != ".git" {
            collect(root, &path, out);
        } else if ty.is_file()
            && path.extension().is_some_and(|e| e == "rs")
            && let Ok(rel) = path.strip_prefix(root)
        {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}
