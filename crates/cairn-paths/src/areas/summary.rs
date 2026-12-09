//! A summary and a grade for each area, from the graded and summarised nodes.

use std::collections::{BTreeMap, HashMap};

use cairn_core::{Node, NodeId, NodeKind, Summary, SummarySource};
use cairn_enrich::complexity::{aggregate, is_file_node, rolls_up};
use cairn_enrich::summary::clip;

use super::Areas;

impl Areas {
    /// Fills `summary` and `complexity` of every area from `nodes`, which
    /// enrichment, [`cairn_enrich::complexity::grade_nodes`] and
    /// [`cairn_enrich::summary::summarise_nodes`] have processed.
    ///
    /// The summary reads `<name>: <n> symbols in <k> files; centred on <hub>, <hub>`,
    /// with the area's name (from its modules) and up to three hub labels, marked [`SummarySource::Graph`].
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
            let graded = members.iter().filter(|n| rolls_up(n));
            area.complexity = aggregate(graded.filter_map(|n| n.complexity));
            let count = members
                .iter()
                .filter(|n| !is_file_node(n) && n.kind != NodeKind::External)
                .count();
            let mut files: Vec<&str> = members
                .iter()
                .filter(|n| n.kind != NodeKind::External)
                .filter_map(|n| n.file.as_deref())
                .collect();
            files.sort_unstable();
            files.dedup();
            let agent = area
                .summary
                .as_ref()
                .is_some_and(|s| s.source == SummarySource::Agent);
            if agent {
                continue; // an agent's line stays; the grade was refreshed above
            }
            if count == 0 && files.is_empty() {
                area.summary = None;
                continue;
            }
            let mut hubs: Vec<String> = Vec::new();
            for n in area.hubs.iter().filter_map(|h| nodes.get(h)) {
                let label = n.label.split_whitespace().collect::<Vec<_>>().join(" ");
                let label = label
                    .trim_start_matches('.')
                    .trim_end_matches("()")
                    .to_owned();
                if !label.is_empty() && !hubs.contains(&label) {
                    hubs.push(label);
                }
            }
            hubs.truncate(3);
            let mut text = format!(
                "{}: {count} {} in {} {}",
                area.name,
                if count == 1 { "symbol" } else { "symbols" },
                files.len(),
                if files.len() == 1 { "file" } else { "files" },
            );
            if !hubs.is_empty() {
                text.push_str("; centred on ");
                text.push_str(&hubs.join(", "));
            }
            area.summary = Some(Summary {
                text: clip(&text),
                source: SummarySource::Graph,
            });
        }
    }
}
