//! A summary and a grade for each area, from the graded and summarised nodes.

use std::collections::{BTreeMap, HashMap};

use cairn_core::{Node, NodeId, NodeKind, Summary, SummarySource};
use cairn_enrich::complexity::{aggregate, is_file_node};

use super::Areas;

impl Areas {
    /// Fills `summary` and `complexity` of every area from `nodes`, which
    /// enrichment, [`cairn_enrich::complexity::grade_nodes`] and
    /// [`cairn_enrich::summary::summarise_nodes`] have processed.
    ///
    /// The summary reads `<n> symbols in <k> files; centred on <hub>, <hub>`,
    /// with the labels of up to three hubs, marked [`SummarySource::Graph`].
    /// The grade is the [`aggregate`] of the grades of the area's symbols.
    /// An area whose nodes are all unknown to `nodes` gets neither.
    pub fn describe(&mut self, nodes: &HashMap<NodeId, Node>) {
        let mut symbols: BTreeMap<&cairn_core::AreaId, Vec<&Node>> = BTreeMap::new();
        for (id, area) in &self.by_node {
            if let Some(n) = nodes.get(id) {
                symbols.entry(area).or_default().push(n);
            }
        }
        for area in &mut self.areas {
            let members = symbols.get(&area.id).map(Vec::as_slice).unwrap_or_default();
            let code = members.iter().filter(|n| !is_file_node(n));
            area.complexity = aggregate(code.clone().filter_map(|n| n.complexity));
            let count = code.filter(|n| n.kind != NodeKind::External).count();
            let mut files: Vec<&str> = members.iter().filter_map(|n| n.file.as_deref()).collect();
            files.sort_unstable();
            files.dedup();
            if count == 0 && files.is_empty() {
                area.summary = None;
                continue;
            }
            let hubs: Vec<&str> = area
                .hubs
                .iter()
                .filter_map(|h| nodes.get(h))
                .map(|n| n.label.as_str())
                .take(3)
                .collect();
            let mut text = format!(
                "{count} {} in {} {}",
                if count == 1 { "symbol" } else { "symbols" },
                files.len(),
                if files.len() == 1 { "file" } else { "files" },
            );
            if !hubs.is_empty() {
                text.push_str("; centred on ");
                text.push_str(&hubs.join(", "));
            }
            area.summary = Some(Summary {
                text,
                source: SummarySource::Graph,
            });
        }
    }
}
