//! Every file under `fixtures/api/` matches the spec and the Rust types.

use std::collections::BTreeSet;

use crate::support::*;
use cairn_core::api::{
    DiffOverlay, DiffStatus, DomainStatus, DomainView, EXPORT_SCHEMA_VERSION, Event, GraphExport,
    GraphFilter, HierarchyView, NodeDetail, RepoSummary, SourceSlice, Subgraph, Trace,
};
use cairn_core::{
    AreaId, CategoryCount, DomainId, Edge, ErrorBody, HierarchyId, HierarchyItem, HierarchyLevel,
    LOCAL_LEARNER, Link, Narration, Node, NodeCategory, NodeId, NodeKind, Path, Progress, StepId,
    Summary, SummarySource,
};
use serde_json::Value;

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
                assert_counts_add_up(&view, &what);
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

/// The one file or symbol an item adds to its own counts, under the category
/// of its node. A directory adds nothing. A file that stands for no node is
/// counted under the one category its own counts give it.
fn own_count(item: &HierarchyItem, nodes: &[Node], what: &str) -> Option<CategoryCount> {
    let (files, symbols) = match item.level {
        HierarchyLevel::File => (1, 0),
        HierarchyLevel::Symbol => (0, 1),
        _ => return None,
    };
    let node = nodes
        .iter()
        .find(|node| Some(&node.id) == item.node.as_ref());
    let category = match (node, item.counts.as_slice()) {
        (Some(node), _) => node.category,
        (None, [only]) if item.level == HierarchyLevel::File => only.category,
        _ => panic!(
            "{what}: `{}` stands for no node, so its counts must name its one category",
            item.id
        ),
    };
    Some(CategoryCount {
        category,
        files,
        symbols,
    })
}

/// The counts of an opened item are its own file or symbol plus the counts
/// of its children, with one entry for each category, in category order.
fn assert_counts_add_up(view: &HierarchyView, what: &str) {
    let mut sum: std::collections::BTreeMap<NodeCategory, (u32, u32)> = Default::default();
    let parts = view
        .children
        .iter()
        .flat_map(|child| child.counts.iter().copied())
        .chain(own_count(&view.item, &view.nodes, what));
    for part in parts {
        let total = sum.entry(part.category).or_default();
        total.0 += part.files;
        total.1 += part.symbols;
    }
    let expected: Vec<CategoryCount> = sum
        .into_iter()
        .map(|(category, (files, symbols))| CategoryCount {
            category,
            files,
            symbols,
        })
        .collect();
    assert_eq!(
        view.item.counts, expected,
        "{what}: the counts of `{}`",
        view.item.id
    );
}

/// Every hierarchy item anywhere inside a JSON value.
fn items_within(value: &Value, out: &mut Vec<HierarchyItem>) {
    match value {
        Value::Object(map) => {
            if ["id", "level", "parent", "children"]
                .iter()
                .all(|field| map.contains_key(*field))
            {
                out.push(read(value));
            }
            map.values().for_each(|inner| items_within(inner, out));
        }
        Value::Array(items) => items.iter().for_each(|inner| items_within(inner, out)),
        _ => {}
    }
}

/// Every hierarchy item of every mock response, by id.
fn items_in_fixtures() -> std::collections::BTreeMap<HierarchyId, HierarchyItem> {
    let mut found = Vec::new();
    for fixture in fixtures() {
        if matches!(fixture.kind, FixtureKind::Response { .. }) {
            items_within(&fixture.json(), &mut found);
        }
    }
    found
        .into_iter()
        .map(|item| (item.id.clone(), item))
        .collect()
}

/// What the spec says of the counts of any one item: one entry for each
/// category, in category order, and none for a category with nothing in it.
/// An item is also written the same way in every mock.
#[test]
fn items_in_fixtures_keep_the_promises_of_the_spec() {
    let mut seen: std::collections::BTreeMap<HierarchyId, HierarchyItem> = Default::default();
    for fixture in fixtures() {
        if !matches!(fixture.kind, FixtureKind::Response { .. }) {
            continue;
        }
        let mut found = Vec::new();
        items_within(&fixture.json(), &mut found);
        for item in found {
            let what = format!("fixtures/api/{}: `{}`", fixture.name, item.id);
            assert!(
                item.counts
                    .windows(2)
                    .all(|pair| pair[0].category < pair[1].category),
                "{what}: one entry for each category, in the order of `NodeCategory`"
            );
            assert!(
                item.counts.iter().all(|c| c.files + c.symbols > 0),
                "{what}: a category with nothing in it is listed"
            );
            let first = seen.entry(item.id.clone()).or_insert_with(|| item.clone());
            assert_eq!(
                &item, first,
                "{what}: the item is written differently elsewhere"
            );
        }
    }
    assert!(
        seen.values().any(|item| item.counts.len() > 1),
        "the mocks show an item that holds more than one category"
    );
}

/// Every node anywhere inside a JSON value, as the Rust type reads it.
fn nodes_within(value: &Value, out: &mut Vec<(Node, Value)>) {
    match value {
        Value::Object(map) => {
            if ["id", "kind", "label", "content_hash"]
                .iter()
                .all(|field| map.contains_key(*field))
            {
                out.push((read(value), value.clone()));
            }
            map.values().for_each(|inner| nodes_within(inner, out));
        }
        Value::Array(items) => items.iter().for_each(|inner| nodes_within(inner, out)),
        _ => {}
    }
}

fn assert_summary_is_one_line(summary: &Summary, what: &str) {
    assert!(
        !summary.text.trim().is_empty() && !summary.text.contains(['\n', '\r']),
        "{what}: a summary is one line of text"
    );
}

/// What the spec says of the category, grade and summary of a node, checked
/// on every node of every mock response. A UI moving between mocked views
/// also meets one node the same way each time.
#[test]
fn nodes_in_fixtures_keep_the_promises_of_the_spec() {
    let mut seen: std::collections::BTreeMap<NodeId, (Value, String)> = Default::default();
    let mut sources = Vec::new();
    let mut categories = BTreeSet::new();
    for fixture in fixtures() {
        if !matches!(fixture.kind, FixtureKind::Response { .. }) {
            continue;
        }
        let mut found = Vec::new();
        nodes_within(&fixture.json(), &mut found);
        for (node, written) in found {
            let what = format!("fixtures/api/{}: `{}`", fixture.name, node.id);
            if node.kind == NodeKind::External {
                assert_eq!(
                    (node.category, node.complexity),
                    (NodeCategory::Code, None),
                    "{what}: an external name is `code` and has no grade"
                );
            }
            if let Some(summary) = &node.summary {
                assert_summary_is_one_line(summary, &what);
                if summary.source == SummarySource::DocComment {
                    assert!(
                        node.doc
                            .as_deref()
                            .is_some_and(|doc| doc.starts_with(&summary.text)),
                        "{what}: a `doc_comment` summary opens the doc comment"
                    );
                }
                sources.push(summary.source);
            }
            categories.insert(node.category);
            let (first, at) = seen
                .entry(node.id.clone())
                .or_insert_with(|| (written.clone(), fixture.name.clone()));
            assert_eq!(
                &written, first,
                "{what}: the node is written differently in fixtures/api/{at}"
            );
        }
    }
    assert!(
        sources.contains(&SummarySource::DocComment) && sources.contains(&SummarySource::Graph),
        "the mocks show a summary from a doc comment and one from the graph"
    );
    assert!(
        categories.len() > 1,
        "the mocks show more than one category"
    );
}

/// The promises the spec makes in prose about the workspace operations,
/// checked on their mock responses.
#[test]
fn workspace_fixtures_keep_the_promises_of_the_spec() {
    let spec = spec();
    let operations = operations(&spec);
    let known_items = items_in_fixtures();
    let mut checked = BTreeSet::new();
    for mock in fixtures() {
        let FixtureKind::Response { operation } = &mock.kind else {
            continue;
        };
        let what = format!("fixtures/api/{}", mock.name);
        let (_, schema) = success_schema(&spec, operations[operation.as_str()]);
        let body = mock.json();
        match schema_name(schema).expect("a response is a named schema") {
            "RepoSummary" => {
                let repo: RepoSummary = read(&body);
                for summary in repo.areas.iter().filter_map(|area| area.summary.as_ref()) {
                    assert_summary_is_one_line(summary, &what);
                }
            }
            "DomainView" => {
                let view: DomainView = read(&body);
                let domains: BTreeSet<&DomainId> = view.domains.iter().map(|d| &d.id).collect();
                assert_eq!(
                    domains.len(),
                    view.domains.len(),
                    "{what}: a domain id is used twice"
                );
                let flows: BTreeSet<_> = view.flows.iter().map(|flow| &flow.id).collect();
                assert_eq!(
                    flows.len(),
                    view.flows.len(),
                    "{what}: a flow id is used twice"
                );
                let steps = || view.flows.iter().flat_map(|flow| &flow.steps);
                for step in steps() {
                    assert!(
                        domains.contains(&step.within),
                        "{what}: a step is within `{}`, which is not a domain of the view",
                        step.within
                    );
                }
                let named = view
                    .domains
                    .iter()
                    .flat_map(|domain| &domain.entities)
                    .chain(steps().flat_map(|step| &step.cites));
                let named: BTreeSet<&NodeId> = named.collect();
                assert_nodes_resolve(&view.nodes, named.iter().copied(), &what);
                assert_eq!(
                    named.len(),
                    view.nodes.len(),
                    "{what}: `nodes` holds no node the view does not name"
                );
                for domain in &view.domains {
                    assert_summary_is_one_line(&domain.summary, &what);
                    assert_eq!(
                        domain.summary.source,
                        SummarySource::Agent,
                        "{what}: an agent wrote the summary of `{}`",
                        domain.id
                    );
                }
                match view.status {
                    DomainStatus::Ready | DomainStatus::Stale => assert!(
                        !view.domains.is_empty() && !view.flows.is_empty(),
                        "{what}: the mock of a view that is kept shows domains and flows"
                    ),
                    DomainStatus::AgentRequired => assert!(
                        view.domains.is_empty() && view.flows.is_empty() && view.nodes.is_empty(),
                        "{what}: with no view the lists are empty"
                    ),
                }
                checked.insert(format!("DomainView {:?}", view.status));
            }
            "DiffOverlay" => {
                let diff: DiffOverlay = read(&body);
                assert_nodes_resolve(
                    &diff.nodes,
                    diff.changed.iter().chain(&diff.affected),
                    &what,
                );
                let marked: BTreeSet<&NodeId> = diff.changed.iter().chain(&diff.affected).collect();
                assert_eq!(
                    marked.len(),
                    diff.changed.len() + diff.affected.len(),
                    "{what}: a node is listed once, as changed or as affected"
                );
                assert_eq!(
                    marked.len(),
                    diff.nodes.len(),
                    "{what}: `nodes` holds no other node"
                );
                for items in [&diff.changed_items, &diff.affected_items] {
                    let once: BTreeSet<&HierarchyId> = items.iter().collect();
                    assert_eq!(once.len(), items.len(), "{what}: an item is listed twice");
                    // An item with a marked node below it has a parent with
                    // one too, and the parent comes first.
                    for (at, id) in items.iter().enumerate() {
                        let Some(parent) =
                            known_items.get(id).and_then(|item| item.parent.as_ref())
                        else {
                            continue;
                        };
                        assert!(
                            items[..at].contains(parent),
                            "{what}: `{parent}` is listed before its child `{id}`"
                        );
                    }
                }
                // The item of each marked node is listed, where a mock shows it.
                for (nodes, items) in [
                    (&diff.changed, &diff.changed_items),
                    (&diff.affected, &diff.affected_items),
                ] {
                    for item in known_items.values() {
                        if item.node.as_ref().is_some_and(|node| nodes.contains(node)) {
                            assert!(
                                items.contains(&item.id),
                                "{what}: `{}` stands for a marked node and is not listed",
                                item.id
                            );
                        }
                    }
                }
                assert_eq!(
                    diff.changed.is_empty(),
                    diff.changed_items.is_empty(),
                    "{what}: a changed node lies in at least one item"
                );
                assert_eq!(
                    diff.affected.is_empty(),
                    diff.affected_items.is_empty(),
                    "{what}: an affected node lies in at least one item"
                );
                match diff.status {
                    DiffStatus::Ready => {
                        let base = diff.base.as_deref().unwrap_or_default();
                        assert!(
                            base.len() >= 40 && base.chars().all(|c| c.is_ascii_hexdigit()),
                            "{what}: `base` is a full commit hash"
                        );
                    }
                    DiffStatus::GitRequired => assert!(
                        diff.base.is_none() && marked.is_empty(),
                        "{what}: with no git there is no base and nothing is marked"
                    ),
                }
                checked.insert(format!("DiffOverlay {:?}", diff.status));
            }
            "GraphExport" => {
                let export: GraphExport = read(&body);
                assert_eq!(export.schema_version, EXPORT_SCHEMA_VERSION, "{what}");
                let request: GraphFilter = read(&fixture("exportGraph.request.json").json());
                assert_eq!(
                    export.filter, request,
                    "{what}: the export records the filter of exportGraph.request.json"
                );
                let ends = export
                    .edges
                    .iter()
                    .flat_map(|edge| [&edge.source, &edge.target]);
                assert_nodes_resolve(&export.nodes, ends, &what);
                let filter = &export.filter;
                assert!(
                    filter.areas.is_empty(),
                    "{what}: no mock says which area a node is in, so this one cannot filter by area"
                );
                let passes = |list_is_empty: bool, listed: bool| list_is_empty || listed;
                for node in &export.nodes {
                    assert!(
                        passes(filter.kinds.is_empty(), filter.kinds.contains(&node.kind))
                            && passes(
                                filter.categories.is_empty(),
                                filter.categories.contains(&node.category)
                            )
                            && passes(
                                filter.complexities.is_empty(),
                                node.complexity
                                    .is_some_and(|grade| filter.complexities.contains(&grade))
                            ),
                        "{what}: `{}` does not pass the filter",
                        node.id
                    );
                }
                for edge in &export.edges {
                    assert!(
                        passes(
                            filter.confidences.is_empty(),
                            filter.confidences.contains(&edge.confidence)
                        ),
                        "{what}: an edge of `{}` does not pass the filter",
                        edge.source
                    );
                }
                checked.insert("GraphExport".to_owned());
            }
            _ => {}
        }
    }
    let expected = [
        "DiffOverlay GitRequired",
        "DiffOverlay Ready",
        "DomainView AgentRequired",
        "DomainView Ready",
        "DomainView Stale",
        "GraphExport",
    ];
    assert_eq!(
        checked,
        expected.map(str::to_owned).into(),
        "each workspace response has a mock for each of its states"
    );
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
