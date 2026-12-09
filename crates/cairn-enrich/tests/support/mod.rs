//! Helpers shared by the integration tests.

#![allow(dead_code)]

use cairn_core::{Node, NodeId, NodeKind, Span};
use cairn_enrich::EnrichReport;
use serde_json::{Value, json};

/// A node as the graph adapter gives it: start line only, kind unknown.
pub fn node(id: &str, label: &str, file: Option<&str>, line: Option<u32>) -> Node {
    Node {
        id: NodeId::new(id),
        label: label.to_owned(),
        kind: NodeKind::Unknown,
        file: file.map(str::to_owned),
        span: line.map(|l| Span { start: l, end: l }),
        signature: None,
        doc: None,
        community: Some(0),
        content_hash: None,
    }
}

/// Nodes from a golden input file: `[{id, label, file, line, external?}]`.
pub fn nodes_from_json(input: &str) -> Vec<Node> {
    let rows: Vec<Value> = serde_json::from_str(input).expect("input is JSON");
    rows.iter()
        .map(|r| {
            let mut n = node(
                r["id"].as_str().expect("id"),
                r["label"].as_str().expect("label"),
                r["file"].as_str(),
                r["line"]
                    .as_u64()
                    .map(|l| u32::try_from(l).expect("line fits")),
            );
            if r["external"].as_bool() == Some(true) {
                n.kind = NodeKind::External;
            }
            n
        })
        .collect()
}

/// The report as stable JSON.
pub fn report_json(report: &EnrichReport) -> Value {
    json!({
        "code_nodes": report.code_nodes,
        "matched": report.matched,
        "skipped": report.skipped,
        "files_parsed": report.files_parsed,
        "files_cached": report.files_cached,
        "rules": report
            .rules
            .iter()
            .map(|(rule, n)| (rule.to_string(), json!(n)))
            .collect::<serde_json::Map<_, _>>(),
        "unmatched": report
            .unmatched
            .iter()
            .map(|u| json!({
                "id": u.id,
                "label": u.label,
                "file": u.file,
                "line": u.line,
                "reason": u.reason.to_string(),
            }))
            .collect::<Vec<_>>(),
    })
}
