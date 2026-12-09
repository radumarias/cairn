//! Every file under `fixtures/api/` matches the spec and the Rust types.

use std::collections::BTreeSet;

use crate::support::*;
use cairn_core::api::{
    Event, HierarchyView, NodeDetail, RepoSummary, SourceSlice, Subgraph, Trace,
};
use cairn_core::{
    AreaId, Edge, ErrorBody, HierarchyId, HierarchyLevel, LOCAL_LEARNER, Link, Narration, Node,
    NodeId, Path, Progress, StepId,
};

#[test]
fn every_fixture_validates_against_the_spec_and_round_trips() {
    let spec = spec();
    let operations = operations(&spec);
    let operation = |fixture: &Fixture, id: &str| {
        *operations
            .get(id)
            .unwrap_or_else(|| panic!("fixtures/api/{}: no operation `{id}`", fixture.name))
    };
    let fixtures = fixtures();
    assert!(
        !fixtures.is_empty(),
        "fixtures/api holds the mock responses"
    );

    for fixture in &fixtures {
        let what = format!("fixtures/api/{}", fixture.name);
        match &fixture.kind {
            FixtureKind::Response { operation: id } => {
                let (media, schema) = success_schema(&spec, operation(fixture, id));
                assert_eq!(
                    media, "application/json",
                    "{what}: `{id}` answers with {media}"
                );
                let body = fixture.json();
                validate(&spec, schema, &body, &what);
                let name = schema_name(schema).expect("a response is a named schema");
                if rust_type(name).is_some() {
                    assert_round_trip(name, &body, &what);
                }
            }
            FixtureKind::Request { operation: id } => {
                let schema = request_schema(operation(fixture, id))
                    .unwrap_or_else(|| panic!("{what}: `{id}` takes no request body"));
                validate(&spec, schema, &fixture.json(), &what);
            }
            FixtureKind::Stream { operation: id } => {
                let (media, schema) = success_schema(&spec, operation(fixture, id));
                assert_eq!(
                    media, "text/event-stream",
                    "{what}: `{id}` answers with {media}"
                );
                let events = fixture.events();
                assert!(!events.is_empty(), "{what}: no event");
                for (name, data) in events {
                    validate(&spec, schema, &data, &what);
                    assert_round_trip("Event", &data, &what);
                    assert_eq!(
                        read::<Event>(&data).name(),
                        name,
                        "{what}: the `event` field"
                    );
                }
            }
            FixtureKind::Error { code } => {
                let body = fixture.json();
                validate(&spec, &schema_ref("ErrorBody"), &body, &what);
                assert_round_trip("ErrorBody", &body, &what);
                assert_eq!(body["code"], code.as_str(), "{what}: the code in the name");
            }
        }
    }
}

/// A UI task can build any state against the mocks: each operation has its
/// main response, each request body an example, each error code a body.
#[test]
fn fixtures_cover_every_operation_and_error() {
    let spec = spec();
    let names: BTreeSet<String> = fixtures().into_iter().map(|fixture| fixture.name).collect();
    for (id, operation) in operations(&spec) {
        let (media, _) = success_schema(&spec, operation);
        let main = if media == "text/event-stream" {
            format!("{id}.sse")
        } else {
            format!("{id}.json")
        };
        assert!(names.contains(&main), "fixtures/api/{main} is missing");
        if operation.get("requestBody").is_some() {
            let request = format!("{id}.request.json");
            assert!(
                names.contains(&request),
                "fixtures/api/{request} is missing"
            );
        }
    }
    for error in sample_errors() {
        let name = format!("error.{}.json", code_name(error.code()));
        assert!(names.contains(&name), "fixtures/api/{name} is missing");
        assert_eq!(
            read::<ErrorBody>(&fixture(&name).json()),
            ErrorBody::from(&error),
            "fixtures/api/{name} shows the message the Rust error writes"
        );
    }
}

/// Every id in `wanted` names one of `nodes`, and no node is listed twice.
fn assert_nodes_resolve<'a>(
    nodes: &[Node],
    wanted: impl IntoIterator<Item = &'a NodeId>,
    what: &str,
) {
    let listed: BTreeSet<&NodeId> = nodes.iter().map(|node| &node.id).collect();
    assert_eq!(listed.len(), nodes.len(), "{what}: a node is listed twice");
    for id in wanted {
        assert!(listed.contains(id), "{what}: `{id}` is not in `nodes`");
    }
}

fn assert_links_join<Id: Ord + std::fmt::Display>(
    links: &[Link<Id>],
    items: &BTreeSet<&Id>,
    what: &str,
) {
    let mut joined = BTreeSet::new();
    for link in links {
        for end in [&link.source, &link.target] {
            assert!(
                items.contains(end),
                "{what}: a link names `{end}`, which is not shown"
            );
        }
        assert!(
            link.count > 0,
            "{what}: a link stands for at least one edge"
        );
        assert!(
            joined.insert((&link.source, &link.target, &link.relation)),
            "{what}: two links join `{}` to `{}` by `{}`",
            link.source,
            link.target,
            link.relation
        );
    }
}

/// The promises the spec makes in prose, checked on the M1 mock responses, so
/// that a UI built against the mocks meets the same data the server will send.
#[test]
fn m1_fixtures_keep_the_promises_of_the_spec() {
    let spec = spec();
    let operations = operations(&spec);
    for fixture in fixtures() {
        let FixtureKind::Response { operation } = &fixture.kind else {
            continue;
        };
        let what = format!("fixtures/api/{}", fixture.name);
        let (_, schema) = success_schema(&spec, operations[operation.as_str()]);
        let body = fixture.json();
        match schema_name(schema).expect("a response is a named schema") {
            "RepoSummary" => {
                let repo: RepoSummary = read(&body);
                let named = repo
                    .entry_points
                    .iter()
                    .chain(&repo.hubs)
                    .chain(repo.areas.iter().flat_map(|area| &area.hubs));
                assert_nodes_resolve(&repo.nodes, named, &what);
                let areas: BTreeSet<&AreaId> = repo.areas.iter().map(|area| &area.id).collect();
                assert_eq!(
                    areas.len(),
                    repo.areas.len(),
                    "{what}: an area id is used twice"
                );
                assert_links_join(&repo.area_links, &areas, &what);
                let mut members = BTreeSet::new();
                for member in repo.areas.iter().flat_map(|area| &area.members) {
                    assert!(members.insert(member), "{what}: `{member}` is in two areas");
                }
                let in_areas: u32 = repo.areas.iter().map(|area| area.size).sum();
                assert!(
                    in_areas <= repo.stats.nodes,
                    "{what}: areas hold more nodes than the graph"
                );
            }
            "HierarchyView" => {
                let view: HierarchyView = read(&body);
                let children: Vec<&HierarchyId> =
                    view.children.iter().map(|child| &child.id).collect();
                assert_eq!(
                    children,
                    view.item.children.iter().collect::<Vec<_>>(),
                    "{what}: `children` follows `item.children`"
                );
                for child in &view.children {
                    assert_eq!(
                        child.parent.as_ref(),
                        Some(&view.item.id),
                        "{what}: parent of `{}`",
                        child.id
                    );
                    assert!(
                        child.level >= view.item.level,
                        "{what}: `{}` sits at its parent's level or below it",
                        child.id
                    );
                }
                assert_links_join(&view.links, &children.iter().copied().collect(), &what);
                let named = view
                    .children
                    .iter()
                    .chain([&view.item])
                    .filter_map(|item| item.node.as_ref());
                assert_nodes_resolve(&view.nodes, named, &what);
            }
            "NodeDetail" => {
                let detail: NodeDetail = read(&body);
                if let Some(root) = detail.ancestors.first() {
                    assert_eq!(
                        root.level,
                        HierarchyLevel::Repo,
                        "{what}: ancestors start at the root"
                    );
                    assert_eq!(root.parent, None, "{what}: the root has no parent");
                }
                for pair in detail.ancestors.windows(2) {
                    assert_eq!(
                        pair[1].parent.as_ref(),
                        Some(&pair[0].id),
                        "{what}: parent of `{}`",
                        pair[1].id
                    );
                    assert!(
                        pair[0].children.contains(&pair[1].id),
                        "{what}: `{}` lists `{}`",
                        pair[0].id,
                        pair[1].id
                    );
                }
                if let Some(own) = detail.ancestors.last() {
                    assert_eq!(
                        own.node.as_ref(),
                        Some(&detail.node.id),
                        "{what}: the last ancestor is the node's own item"
                    );
                }
            }
            "SourceSlice" => {
                let slice: SourceSlice = read(&body);
                assert!(
                    slice.span.start >= 1 && slice.span.start <= slice.span.end,
                    "{what}: span"
                );
                assert!(
                    slice.span.end <= slice.total_lines,
                    "{what}: the span ends inside the file"
                );
                let lines =
                    u32::try_from(slice.text.split('\n').count()).expect("a fixture is small");
                assert_eq!(
                    lines,
                    slice.span.end - slice.span.start + 1,
                    "{what}: one line of text for each line of the span"
                );
            }
            "Subgraph" => {
                let subgraph: Subgraph = read(&body);
                let ends = subgraph
                    .edges
                    .iter()
                    .flat_map(|edge| [&edge.source, &edge.target]);
                assert_nodes_resolve(&subgraph.nodes, ends, &what);
                assert!(
                    !subgraph.nodes.is_empty(),
                    "{what}: the requested node is listed even when no edge matches"
                );
            }
            "Trace" => {
                let trace: Trace = read(&body);
                if trace.nodes.is_empty() {
                    assert!(trace.edges.is_empty(), "{what}: no node, so no edge");
                } else {
                    assert_eq!(
                        trace.nodes.len(),
                        trace.edges.len() + 1,
                        "{what}: n edges join n + 1 nodes"
                    );
                }
                for (i, edge) in trace.edges.iter().enumerate() {
                    let (a, b) = (&trace.nodes[i].id, &trace.nodes[i + 1].id);
                    let forwards = (&edge.source, &edge.target) == (a, b);
                    let backwards = (&edge.source, &edge.target) == (b, a);
                    assert!(
                        forwards || backwards,
                        "{what}: edge {i} joins node {i} to node {}",
                        i + 1
                    );
                }
                let weakest = trace
                    .edges
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| {
                        let score = |edge: &Edge| edge.score.unwrap_or(0.0);
                        a.confidence
                            .cmp(&b.confidence)
                            .then(score(a).total_cmp(&score(b)))
                    })
                    .map(|(i, _)| u32::try_from(i).expect("a fixture is small"));
                assert_eq!(trace.weakest, weakest, "{what}: the weakest hop");
            }
            _ => {}
        }
    }
}

/// Each node a path's steps and checkpoints name by id.
fn nodes_named_by(path: &Path) -> Vec<&NodeId> {
    let mut named = Vec::new();
    for step in &path.steps {
        named.extend(&step.focus);
        if let Some(checkpoint) = &step.checkpoint {
            named.push(&checkpoint.subject);
            named.extend(&checkpoint.choices);
            named.extend(&checkpoint.expected);
            for edge in &checkpoint.edges {
                named.extend([&edge.source, &edge.target]);
            }
        }
    }
    named
}

/// The M2 and M3 operations are only sketched, but the UI is built against
/// their mocks, so those keep the promises their schemas make in prose too:
/// a `nodes` list names each node once, a step id is unique across all paths,
/// and an answer cites only code inside its subgraph.
#[test]
fn sketch_fixtures_keep_the_promises_of_the_spec() {
    let spec = spec();
    let operations = operations(&spec);
    let mut checked = BTreeSet::new();
    for fixture in fixtures() {
        let FixtureKind::Response { operation } = &fixture.kind else {
            continue;
        };
        let what = format!("fixtures/api/{}", fixture.name);
        let (_, schema) = success_schema(&spec, operations[operation.as_str()]);
        let body = fixture.json();
        let name = schema_name(schema).expect("a response is a named schema");
        let paths: Vec<Path> = match name {
            "PathList" => read(&body["paths"]),
            "PathView" => {
                let path: Path = read(&body["path"]);
                let nodes: Vec<Node> = read(&body["nodes"]);
                assert_nodes_resolve(&nodes, nodes_named_by(&path), &what);
                vec![path]
            }
            "ChangePrep" => {
                let reading: Path = read(&body["reading"]);
                let nodes: Vec<Node> = read(&body["nodes"]);
                let target: NodeId = read(&body["target"]);
                let affected: Vec<NodeId> = read(&body["affected"]);
                let tests: Vec<NodeId> = read(&body["tests"]);
                let named = nodes_named_by(&reading)
                    .into_iter()
                    .chain([&target])
                    .chain(&affected)
                    .chain(&tests);
                assert_nodes_resolve(&nodes, named, &what);
                vec![reading]
            }
            "Answer" => {
                let subgraph: Subgraph = read(&body["subgraph"]);
                let ends = subgraph
                    .edges
                    .iter()
                    .flat_map(|edge| [&edge.source, &edge.target]);
                assert_nodes_resolve(&subgraph.nodes, ends, &what);
                if !body["answer"].is_null() {
                    let answer: Narration = read(&body["answer"]);
                    for citation in answer.sentences.iter().flat_map(|s| &s.citations) {
                        let inside = subgraph.nodes.iter().any(|node| {
                            node.file.as_deref() == Some(citation.file.as_str())
                                && node.span.is_some_and(|span| {
                                    (span.start..=span.end).contains(&citation.line)
                                })
                        });
                        assert!(
                            inside,
                            "{what}: {}:{} is cited but lies in no node of the subgraph",
                            citation.file, citation.line
                        );
                    }
                }
                Vec::new()
            }
            _ => continue,
        };
        let mut steps: BTreeSet<&StepId> = BTreeSet::new();
        for step in paths.iter().flat_map(|path| &path.steps) {
            assert!(
                steps.insert(&step.id),
                "{what}: the step id `{}` is used twice",
                step.id
            );
        }
        checked.insert(name);
    }
    assert_eq!(
        checked,
        BTreeSet::from(["Answer", "ChangePrep", "PathList", "PathView"]),
        "every sketched response with nodes or steps in it has a fixture"
    );
}

#[test]
fn the_local_learner_is_the_one_in_the_fixtures() {
    let stored: Progress = read(&fixture("markProgress.json").json());
    assert_eq!(stored.learner, LOCAL_LEARNER);
}
