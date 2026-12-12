//! Files graphify lists without symbols get a category, not just `unknown`.

mod support;

use cairn_core::{NodeCategory, NodeKind};
use cairn_enrich::SourceRoots;
use support::node;

#[test]
fn non_code_files_are_classified_and_external_names_are_left_alone() {
    let mut nodes = vec![
        node("cargo", "Cargo.toml", Some("Cargo.toml"), Some(1)),
        node("ci", "ci.yml", Some(".github/workflows/ci.yml"), Some(1)),
        node("readme", "README.md", Some("README.md"), Some(1)),
        node("ext", "serde", None, None),
    ];
    nodes[3].kind = NodeKind::External;
    cairn_enrich::enrich(
        &SourceRoots::single(std::path::Path::new("/nonexistent")),
        &mut nodes,
    );
    let cats: Vec<_> = nodes.iter().map(|n| n.category).collect();
    assert_eq!(
        cats,
        [
            NodeCategory::Config,
            NodeCategory::Infra,
            NodeCategory::Docs,
            NodeCategory::Code
        ]
    );
    assert_eq!(nodes[0].kind, NodeKind::File);
    assert_eq!(nodes[3].kind, NodeKind::External);
}
