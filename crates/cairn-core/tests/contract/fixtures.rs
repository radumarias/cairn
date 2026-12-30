//! Every file under `fixtures/api/` matches the spec and the Rust types.

use std::collections::BTreeSet;

use crate::support::*;
use cairn_core::api::{
    DiffOverlay, DiffStatus, DomainStatus, DomainView, EXPORT_SCHEMA_VERSION, Event, GraphExport,
    GraphFilter, HierarchyView, NodeDetail, RepoEntry, RepoSummary, SourceSlice, Subgraph, Trace,
};
use cairn_core::atlas::{Atlas, LanguageIdeas};
use cairn_core::trail::{
    Anchor, Chapter, Drawing, QuestionKind, StageKind, StopQuestion, Trail, TrailProgress,
};
use cairn_core::{
    Area, AreaId, CategoryCount, Confidence, DomainId, Edge, ErrorBody, HierarchyId, HierarchyItem,
    HierarchyLevel, LOCAL_LEARNER, Link, Node, NodeCategory, NodeId, NodeKind,
    PROGRESS_EXPORT_SCHEMA_VERSION, Path, PathKind, PlanProblemKind, Progress, ProgressExport,
    ProgressState, Relation, Sentence, Step, StepId, Summary, SummarySource,
};
use serde_json::{Value, json};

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

/// What the spec says of the repositories of a summary. With one repository
/// the list is empty. In a system every area and every entry point is in one
/// repository, and a file of a repository starts with the repository's name.
fn assert_repos_divide_the_summary(repo: &RepoSummary, what: &str) {
    let mut names = BTreeSet::new();
    let mut items = BTreeSet::new();
    let mut areas = BTreeSet::new();
    let mut entry_points = BTreeSet::new();
    for entry in &repo.repos {
        let name = &entry.name;
        assert!(
            names.insert(name),
            "{what}: two repositories are called `{name}`"
        );
        assert!(
            items.insert(&entry.item),
            "{what}: `{name}` shares its item with another repository"
        );
        assert_ne!(
            entry.item, repo.root,
            "{what}: the item of `{name}` is the root"
        );
        for area in &entry.areas {
            assert!(
                areas.insert(area),
                "{what}: `{area}` is in two repositories"
            );
        }
        for node in &entry.entry_points {
            assert!(
                entry_points.insert(node),
                "{what}: `{node}` starts two repositories"
            );
        }
    }
    let area_names = |ids: &mut dyn Iterator<Item = &Area>| {
        let mut seen = BTreeSet::new();
        for area in ids {
            assert!(
                seen.insert(&area.name),
                "{what}: two areas of one repository are called `{}`",
                area.name
            );
        }
    };
    if repo.repos.is_empty() {
        area_names(&mut repo.areas.iter());
        return;
    }
    assert_eq!(
        areas,
        repo.areas.iter().map(|area| &area.id).collect(),
        "{what}: each area is in one repository, and `repos` names no other area"
    );
    assert_eq!(
        entry_points,
        repo.entry_points.iter().collect(),
        "{what}: each entry point is in one repository, and `repos` names no other"
    );
    for entry in &repo.repos {
        let own = || {
            repo.areas
                .iter()
                .filter(|area| entry.areas.contains(&area.id))
        };
        area_names(&mut own());
        // Each node the summary resolves for this repository lies in a file
        // of it: `<name>/<path in the repository>`.
        let prefix = format!("{}/", entry.name);
        let named = own().flat_map(|area| &area.hubs).chain(&entry.entry_points);
        for id in named {
            let file = repo
                .nodes
                .iter()
                .find(|node| &node.id == id)
                .and_then(|node| node.file.as_deref())
                .unwrap_or_else(|| panic!("{what}: `{id}` is in `nodes`, with a file"));
            assert!(
                file.starts_with(&prefix) && file.len() > prefix.len(),
                "{what}: `{id}` is in `{}`, so its file starts with `{prefix}`: `{file}`",
                entry.name
            );
        }
    }
}

/// The level of the root in a mock: the system in the variant `system` of an
/// operation and in a variant `system-<name>` (for instance
/// `getHierarchy.system-core.json`, a repository opened inside a system), the
/// repository in every other mock.
fn root_level(fixture: &Fixture) -> HierarchyLevel {
    // The name is `<operationId>.<variant>.json`; `getRepo.json` has no variant.
    let parts: Vec<&str> = fixture.name.split('.').collect();
    let system = |variant: &str| variant == "system" || variant.starts_with("system-");
    if parts.len() == 3 && system(parts[1]) {
        HierarchyLevel::System
    } else {
        HierarchyLevel::Repo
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
                assert_repos_divide_the_summary(&repo, &what);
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
                        root_level(&fixture),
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

/// The mocks of one variant are served together, so they describe the same
/// thing: `getRepo` names the root that `getHierarchy` opens when no id is
/// given. The main mocks show one repository and the `system` mocks a system
/// of two with a link between them, which is what the UI tasks build against.
#[test]
fn repo_and_hierarchy_fixtures_agree_on_what_is_served() {
    let one: RepoSummary = read(&fixture("getRepo.json").json());
    let tree: HierarchyView = read(&fixture("getHierarchy.json").json());
    assert!(
        one.repos.is_empty(),
        "getRepo.json shows one repository, so it lists none"
    );
    assert_eq!(tree.item.id, one.root, "getHierarchy.json opens the root");
    assert_eq!(
        (tree.item.level, &tree.item.parent, &tree.item.label),
        (HierarchyLevel::Repo, &None, &one.name),
        "getHierarchy.json: the root of one repository"
    );

    let what = "fixtures/api/getRepo.system.json and getHierarchy.system.json";
    let system: RepoSummary = read(&fixture("getRepo.system.json").json());
    let tree: HierarchyView = read(&fixture("getHierarchy.system.json").json());
    assert_eq!(tree.item.id, system.root, "{what}: the root");
    assert_eq!(
        (tree.item.level, &tree.item.parent, &tree.item.label),
        (HierarchyLevel::System, &None, &system.name),
        "{what}: the root of a system is the system"
    );
    assert_eq!(system.repos.len(), 2, "{what}: two repositories");
    // The repositories are the children of the root, in the same order, and
    // each item carries the repository's name.
    let shown: Vec<(&HierarchyId, &str, HierarchyLevel)> = tree
        .children
        .iter()
        .map(|child| (&child.id, child.label.as_str(), child.level))
        .collect();
    let listed: Vec<(&HierarchyId, &str, HierarchyLevel)> = system
        .repos
        .iter()
        .map(|entry| (&entry.item, entry.name.as_str(), HierarchyLevel::Repo))
        .collect();
    assert_eq!(
        shown, listed,
        "{what}: `repos` and the children of the root"
    );
    assert!(
        tree.children.iter().all(|child| child.node.is_none()),
        "{what}: a repository stands for no graph node"
    );

    // The links between the repositories are the links between their areas,
    // rolled up once more.
    let repo_of = |area: &AreaId| -> &RepoEntry {
        system
            .repos
            .iter()
            .find(|entry| entry.areas.contains(area))
            .expect("each area is in one repository")
    };
    let mut crossing: std::collections::BTreeMap<_, (u32, Confidence)> = Default::default();
    for link in &system.area_links {
        let (from, to) = (repo_of(&link.source), repo_of(&link.target));
        if from.item == to.item {
            continue;
        }
        let sum = crossing
            .entry((&from.item, &to.item, &link.relation))
            .or_insert((0, link.confidence));
        sum.0 += link.count;
        sum.1 = sum.1.min(link.confidence);
    }
    let between: std::collections::BTreeMap<_, _> = tree
        .links
        .iter()
        .map(|link| {
            (
                (&link.source, &link.target, &link.relation),
                (link.count, link.confidence),
            )
        })
        .collect();
    assert!(!between.is_empty(), "{what}: a link between the two");
    assert_eq!(
        between, crossing,
        "{what}: the links of the root and the area links that cross"
    );
    // The checkout beside a repository may not be the version it is built
    // against, so nothing between two repositories is read as certain.
    assert!(
        between
            .values()
            .all(|(_, confidence)| *confidence < Confidence::Extracted),
        "{what}: no edge between repositories is `EXTRACTED`"
    );
    let dependency = Relation::new(Relation::CRATE_DEPENDS_ON);
    assert!(
        between
            .keys()
            .any(|(_, _, relation)| **relation == dependency),
        "{what}: the mocks show that one repository depends on the other"
    );

    // Area names are unique inside a repository only; the mock shows two
    // repositories that each have an area of the same name.
    let names: BTreeSet<&str> = system.areas.iter().map(|a| a.name.as_str()).collect();
    assert!(
        names.len() < system.areas.len(),
        "{what}: two repositories each have an area of the same name"
    );
    // One repository has a README and one has none; one has an entry point
    // and one, a library, has none.
    let with = |has: fn(&RepoEntry) -> bool| system.repos.iter().filter(|e| has(e)).count();
    assert_eq!(
        with(|entry| entry.readme.is_some()),
        1,
        "{what}: one repository with a README, one without"
    );
    assert_eq!(
        with(|entry| !entry.entry_points.is_empty()),
        1,
        "{what}: one repository with an entry point, one without"
    );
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
            // The root is the one item with no parent, at the topmost level
            // of its tree. With one repository no item is a system, and a
            // repository below a root is the child of a system.
            let top = root_level(&fixture);
            assert_eq!(
                item.parent.is_none(),
                item.level == top,
                "{what}: the root, and only the root, is at level {top:?}"
            );
            assert!(item.level >= top, "{what}: no item sits above the root");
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

/// What the spec says of a plan, checked on one path of a mock: only a plan
/// has notes and problems, and a problem points at a step the path has.
/// `shown` collects what the mocks show, so a UI task finds each case.
fn assert_plan_promises(path: &Path, shown: &mut BTreeSet<String>, what: &str) {
    let what = format!("{what}: `{}`", path.id);
    if path.kind != PathKind::Plan {
        assert!(path.problems.is_empty(), "{what}: only a plan has problems");
        assert!(
            path.steps.iter().all(|step| step.note.is_none()),
            "{what}: only a plan has notes"
        );
        return;
    }
    let step = |id: &StepId| path.steps.iter().find(|step| &step.id == id);
    for problem in &path.problems {
        let about = problem.step.as_ref().map(|id| {
            step(id).unwrap_or_else(|| panic!("{what}: a problem names `{id}`, which is no step"))
        });
        assert!(
            !problem.message.trim().is_empty(),
            "{what}: a problem says what is wrong"
        );
        match problem.kind {
            PlanProblemKind::Unreadable => assert!(
                about.is_none() && path.steps.is_empty(),
                "{what}: an unreadable plan has no steps, so its problem names none"
            ),
            PlanProblemKind::TargetMissing => {}
            PlanProblemKind::NoteOutdated => assert!(
                about.is_some(),
                "{what}: an outdated note is the note of a step"
            ),
        }
        let whose = if about.is_some() {
            "a step"
        } else {
            "the plan"
        };
        shown.insert(format!("{:?} of {whose}", problem.kind));
    }
    for step in &path.steps {
        if step.note.is_some() {
            shown.insert("a note".to_owned());
        }
        if step.source.is_none() && step.focus.is_empty() {
            shown.insert("a step with no code".to_owned());
        }
    }
}

/// The M2, M3 and M4 operations are only sketched, but the UI is built
/// against their mocks, so those keep the promises their schemas make in
/// prose too: a `nodes` list names each node once, a step id appears once in
/// a path and names the same step wherever it stands, plans come first, and
/// an answer cites only code inside its subgraph.
#[test]
fn sketch_fixtures_keep_the_promises_of_the_spec() {
    let spec = spec();
    let operations = operations(&spec);
    let mut checked = BTreeSet::new();
    let mut plans_show = BTreeSet::new();
    for fixture in fixtures() {
        let FixtureKind::Response { operation } = &fixture.kind else {
            continue;
        };
        let what = format!("fixtures/api/{}", fixture.name);
        let (_, schema) = success_schema(&spec, operations[operation.as_str()]);
        let body = fixture.json();
        let name = schema_name(schema).expect("a response is a named schema");
        let paths: Vec<Path> = match name {
            "PathList" => {
                let paths: Vec<Path> = read(&body["paths"]);
                assert!(
                    paths.is_sorted_by_key(|path| path.kind != PathKind::Plan),
                    "{what}: the plans come before the generated paths"
                );
                let ids: BTreeSet<_> = paths.iter().map(|path| &path.id).collect();
                assert_eq!(ids.len(), paths.len(), "{what}: a path id is used twice");
                paths
            }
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
                let cited: Vec<NodeId> = read(&body["cited"]);
                assert_nodes_resolve(&subgraph.nodes, cited.iter(), &what);
                let paragraphs = body["reply"]["paragraphs"].as_array().unwrap();
                for paragraph in paragraphs {
                    let sentences: Vec<Sentence> = read(&paragraph["sentences"]);
                    for citation in sentences.iter().flat_map(|s| &s.citations) {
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
        // An id names one step. Two paths of one response share a step
        // only when a plan holds it, and it is then written the same in both.
        let mut generated: BTreeSet<&StepId> = BTreeSet::new();
        let mut steps_seen: std::collections::BTreeMap<&StepId, &Step> = Default::default();
        for path in &paths {
            assert_plan_promises(path, &mut plans_show, &what);
            let mut steps: BTreeSet<&StepId> = BTreeSet::new();
            for step in &path.steps {
                assert!(
                    steps.insert(&step.id),
                    "{what}: the step id `{}` is used twice in `{}`",
                    step.id,
                    path.id
                );
                assert!(
                    path.kind == PathKind::Plan || generated.insert(&step.id),
                    "{what}: the step id `{}` is used by two generated paths",
                    step.id
                );
                let first = steps_seen.entry(&step.id).or_insert(step);
                assert_eq!(
                    &step, first,
                    "{what}: the step `{}` is written differently in two paths",
                    step.id
                );
            }
        }
        // A plan can hold a step of a generated path, under the same id.
        if paths
            .iter()
            .filter(|path| path.kind == PathKind::Plan)
            .flat_map(|path| &path.steps)
            .any(|step| generated.contains(&step.id))
        {
            plans_show.insert("a step of a generated path".to_owned());
        }
        checked.insert(name);
    }
    assert_eq!(
        checked,
        BTreeSet::from(["Answer", "ChangePrep", "PathList", "PathView"]),
        "every sketched response with nodes or steps in it has a fixture"
    );
    let expected = [
        "NoteOutdated of a step",
        "TargetMissing of a step",
        "TargetMissing of the plan",
        "Unreadable of the plan",
        "a note",
        "a step of a generated path",
        "a step with no code",
    ];
    assert_eq!(
        plans_show,
        expected.map(str::to_owned).into(),
        "the mocks show a plan in each of its states"
    );
}

/// An export as the spec describes it: the version this build writes, one
/// record for a step, sorted by step, each with the local learner.
fn assert_is_an_export(export: &ProgressExport, what: &str) {
    assert_eq!(
        export.schema_version, PROGRESS_EXPORT_SCHEMA_VERSION,
        "{what}"
    );
    assert!(
        export
            .progress
            .windows(2)
            .all(|pair| pair[0].step < pair[1].step),
        "{what}: one record for a step, sorted by step"
    );
    assert!(
        export
            .progress
            .iter()
            .all(|record| record.learner == LOCAL_LEARNER),
        "{what}: every record has the learner `{LOCAL_LEARNER}`"
    );
    let on = export.exported_on.as_bytes();
    assert!(
        on.len() == 10
            && on.iter().enumerate().all(|(i, c)| if i == 4 || i == 7 {
                *c == b'-'
            } else {
                c.is_ascii_digit()
            }),
        "{what}: `exported_on` is a day as `YYYY-MM-DD`, with no time"
    );
}

/// The step ids of a `listPaths` mock.
fn steps_of(paths_mock: &str) -> BTreeSet<StepId> {
    let paths: Vec<Path> = read(&fixture(paths_mock).json()["paths"]);
    paths
        .into_iter()
        .flat_map(|path| path.steps)
        .map(|step| step.id)
        .collect()
}

/// The records of a `getProgress` mock as an export holds them: sorted by
/// step, a wrong answer written as read unless it is asked for.
fn exported(progress_mock: &str, wrong_answers: bool) -> Vec<Progress> {
    let mut own: Vec<Progress> = read(&fixture(progress_mock).json()["progress"]);
    own.sort_by(|a, b| a.step.cmp(&b.step));
    for record in &mut own {
        if record.state == ProgressState::Failed && !wrong_answers {
            record.state = ProgressState::Read;
        }
    }
    own
}

/// The promises the spec makes in prose about the team operations, checked on
/// their mocks. Of their bodies only `ProgressExport` is a type of this
/// crate; the others are read as the JSON they are. Mocks that a mock server
/// serves together agree: a variant goes with the same variant of the mock
/// it rests on.
#[test]
fn team_fixtures_keep_the_promises_of_the_spec() {
    // exportProgress: what getProgress reports. The request mock leaves
    // wrong answers out; one variant shows the export that keeps them.
    let options = fixture("exportProgress.request.json").json();
    assert_eq!(options["wrong_answers"], false);
    let failed = |records: &[Progress]| {
        records
            .iter()
            .filter(|record| record.state == ProgressState::Failed)
            .count()
    };
    assert_eq!(
        failed(&exported("getProgress.failed.json", true)),
        1,
        "getProgress.failed.json shows one wrong answer"
    );
    for (mock, progress_mock, wrong_answers) in [
        ("exportProgress.json", "getProgress.json", false),
        (
            "exportProgress.failed.json",
            "getProgress.failed.json",
            false,
        ),
        (
            "exportProgress.wrong-answers.json",
            "getProgress.failed.json",
            true,
        ),
    ] {
        let what = format!("fixtures/api/{mock}");
        let export: ProgressExport = read(&fixture(mock).json());
        assert_is_an_export(&export, &what);
        assert_eq!(
            json!(export.learner),
            options["learner"],
            "{what}: the export carries the name of exportProgress.request.json"
        );
        assert_eq!(
            export.progress,
            exported(progress_mock, wrong_answers),
            "{what}: the records of {progress_mock}, sorted by step, wrong answers kept: \
             {wrong_answers}"
        );
        assert_eq!(
            failed(&export.progress),
            usize::from(wrong_answers),
            "{what}: a wrong answer is in the file only when it was asked for"
        );
    }
    let exports = fixtures()
        .into_iter()
        .filter(|mock| {
            matches!(&mock.kind, FixtureKind::Response { operation } if operation == "exportProgress")
        })
        .count();
    assert_eq!(exports, 3, "each mock of exportProgress is checked above");

    // importProgress: every record of the file is counted once, and the
    // counts are the ones the paths and the progress of the main mocks give.
    let file: ProgressExport = read(&fixture("importProgress.request.json").json());
    assert_is_an_export(&file, "fixtures/api/importProgress.request.json");
    let result = fixture("importProgress.json").json();
    let count = |name: &str| result[name].as_u64().expect("a count is a number");
    let known = steps_of("listPaths.json");
    let own: BTreeSet<StepId> = exported("getProgress.json", true)
        .into_iter()
        .map(|record| record.step)
        .collect();
    let number = |keep: &dyn Fn(&StepId) -> bool| {
        file.progress
            .iter()
            .filter(|record| keep(&record.step))
            .count() as u64
    };
    assert_eq!(
        count("unknown"),
        number(&|step| !known.contains(step)),
        "importProgress.json: `unknown` counts the records for no step of listPaths.json"
    );
    assert_eq!(
        count("added"),
        number(&|step| known.contains(step) && !own.contains(step)),
        "importProgress.json: `added` counts the records getProgress.json has no record for"
    );
    assert_eq!(
        count("updated") + count("kept"),
        number(&|step| known.contains(step) && own.contains(step)),
        "importProgress.json: the other records were stored or left out"
    );
    assert!(
        ["added", "updated", "kept", "unknown"]
            .iter()
            .all(|name| count(name) > 0),
        "importProgress.json shows each of the four counts"
    );

    // getTeam: one mock for each state of the view.
    let without_plans = steps_of("listPaths.json");
    let mut checked = BTreeSet::new();
    for mock in fixtures() {
        if !matches!(&mock.kind, FixtureKind::Response { operation } if operation == "getTeam") {
            continue;
        }
        let what = format!("fixtures/api/{}", mock.name);
        let view = mock.json();
        let members = view["members"].as_array().expect("members is a list");
        let unreadable = view["unreadable"].as_array().expect("unreadable is a list");
        let file_of = |entry: &Value| entry["file"].as_str().expect("a file name").to_owned();
        let mut files = BTreeSet::new();
        for list in [members, unreadable] {
            let names: Vec<String> = list.iter().map(file_of).collect();
            assert!(
                names.is_sorted(),
                "{what}: the files are in the order of their names"
            );
            for name in names {
                assert!(
                    name.ends_with(".json") && !name.contains(['/', '\\']),
                    "{what}: `{name}` is a `*.json` file directly in the directory"
                );
                assert!(
                    files.insert(name.clone()),
                    "{what}: `{name}` is listed twice"
                );
            }
        }
        // The steps this checkout has: those of the paths mock served with
        // this one.
        let paths_mock = mock.name.replace("getTeam", "listPaths");
        let with_plan = paths_mock != "listPaths.json"
            && fixtures().iter().any(|other| other.name == paths_mock);
        let known = steps_of(if with_plan {
            &paths_mock
        } else {
            "listPaths.json"
        });
        let mut plan_steps = false;
        for member in members {
            let records: Vec<Progress> = read(&member["report"]["progress"]);
            let steps: BTreeSet<&StepId> = records.iter().map(|record| &record.step).collect();
            assert_eq!(steps.len(), records.len(), "{what}: one record for a step");
            for record in &records {
                assert_eq!(
                    json!(record.learner),
                    member["learner"],
                    "{what}: a record of a member has the member's name as its learner"
                );
                assert!(
                    known.contains(&record.step),
                    "{what}: `{}` is no step of the paths served with it, so it belongs in \
                     `unknown`",
                    record.step
                );
                plan_steps |= !without_plans.contains(&record.step);
            }
        }
        let state = if !view["message"].is_null() {
            assert!(
                members.is_empty() && unreadable.is_empty() && view["not_read"] == 0,
                "{what}: a directory that cannot be used gives no file"
            );
            "unusable"
        } else if files.is_empty() {
            assert_eq!(view["not_read"], 0, "{what}: no file, so none left out");
            "empty"
        } else {
            let stale = json!(ProgressState::Stale);
            let shows = [
                ("two members", members.len() > 1),
                ("a file that is no export", !unreadable.is_empty()),
                (
                    "records for unknown steps",
                    members.iter().any(|member| member["unknown"] != 0),
                ),
                (
                    "a step changed since",
                    members
                        .iter()
                        .flat_map(|member| member["report"]["progress"].as_array())
                        .flatten()
                        .any(|record| record["state"] == stale),
                ),
                ("a step of a plan", plan_steps),
            ];
            checked.extend(shows.iter().filter(|(_, shown)| *shown).map(|(it, _)| *it));
            "files"
        };
        checked.insert(state);
    }
    let expected = [
        "a file that is no export",
        "a step changed since",
        "a step of a plan",
        "empty",
        "files",
        "records for unknown steps",
        "two members",
        "unusable",
    ];
    assert_eq!(
        checked,
        BTreeSet::from(expected),
        "the mocks of the team view show each of its states"
    );
}

#[test]
fn the_local_learner_is_the_one_in_the_fixtures() {
    let stored: Progress = read(&fixture("markProgress.json").json());
    assert_eq!(stored.learner, LOCAL_LEARNER);
}

fn atlas_fixture() -> Atlas {
    read(&fixture("getAtlas.json").json())
}

/// Every number in an atlas points at something, and an end of a link is a
/// symbol or a file.
#[test]
fn the_atlas_fixture_is_whole() {
    let atlas = atlas_fixture();
    let symbols: usize = atlas.files.iter().map(|file| file.symbols.len()).sum();
    let at = |index: u32| usize::try_from(index).expect("an index fits");

    let layers: BTreeSet<&str> = atlas.layers.iter().map(|layer| layer.id.as_str()).collect();
    assert_eq!(layers.len(), atlas.layers.len(), "two layers share an id");
    for group in &atlas.groups {
        assert!(at(group.layer) < atlas.layers.len(), "{}", group.title);
    }
    assert!(
        atlas.files.is_sorted_by(|a, b| a.path < b.path),
        "files are sorted by path"
    );
    for file in &atlas.files {
        let group = &atlas.groups[at(file.group)];
        assert_eq!(group.layer, file.layer, "{}: its group's layer", file.path);
        assert!(file.path.starts_with(&group.path), "{}", file.path);
        assert!(file.in_graph || (file.node.is_none() && file.symbols.is_empty()));
        assert!(
            file.symbols.is_sorted_by_key(|symbol| symbol.span.start),
            "{}: symbols are in the order of their lines",
            file.path
        );
        for symbol in &file.symbols {
            assert!(symbol.span.end <= file.lines, "{}", symbol.id);
            assert!(!matches!(symbol.kind, NodeKind::File | NodeKind::External));
        }
    }

    let links = &atlas.links;
    let count = links.source.len();
    for (name, column) in [
        ("target", links.target.len()),
        ("relation", links.relation.len()),
        ("confidence", links.confidence.len()),
        ("score", links.score.len()),
        ("line", links.line.len()),
    ] {
        assert_eq!(column, count, "`links.{name}` has an entry for each link");
    }
    for end in links.source.iter().chain(&links.target) {
        let (index, len) = match usize::try_from(*end) {
            Ok(symbol) => (symbol, symbols),
            Err(_) => (at((-1 - end).unsigned_abs()), atlas.files.len()),
        };
        assert!(index < len, "a link names end {end}, which is not listed");
    }
    assert!(links.score.iter().all(|score| *score <= 100));
    assert!(
        links
            .relation
            .iter()
            .all(|i| at(*i) < links.relations.len())
    );
    assert!(
        links
            .confidence
            .iter()
            .all(|i| at(*i) < links.confidences.len())
    );
    assert!(!atlas.entry_points.is_empty());
    assert!(atlas.entry_points.iter().all(|i| at(*i) < symbols));

    let ideas: LanguageIdeas = read(&fixture("getIdeas.json").json());
    let file = atlas
        .files
        .iter()
        .find(|file| file.path == ideas.file)
        .expect("the ideas are of a file of the atlas");
    assert!(ideas.marks.is_sorted_by(|a, b| a.line < b.line));
    assert!(ideas.marks.iter().all(|mark| mark.line <= file.lines));
}

/// A place in the code is in the atlas: the file, the lines and the symbol.
fn assert_anchor(atlas: &Atlas, anchor: &Anchor, what: &str) {
    let file = atlas
        .files
        .iter()
        .find(|file| file.path == anchor.file)
        .unwrap_or_else(|| panic!("{what}: `{}` is not a file of the atlas", anchor.file));
    if let Some(span) = anchor.span {
        assert!(
            1 <= span.start && span.start <= span.end && span.end <= file.lines,
            "{what}: lines {} to {} of `{}`",
            span.start,
            span.end,
            file.path
        );
    }
    if let Some(id) = &anchor.node {
        assert!(
            file.symbols.iter().any(|symbol| symbol.id == *id),
            "{what}: `{id}` is not a symbol of `{}`",
            file.path
        );
    }
}

/// A question can be answered: what its kind needs is there, and what it does
/// not need is empty.
fn assert_question(atlas: &Atlas, trail: &Trail, question: &StopQuestion, what: &str) {
    for anchor in question.proof.iter().chain(&question.at) {
        assert_anchor(atlas, anchor, what);
    }
    assert!(!question.proof.is_empty(), "{what}: an answer has a proof");
    let uses = |kinds: &[QuestionKind]| kinds.contains(&question.kind);
    use QuestionKind::{Choose, File, Line, Order, Part};
    for (name, filled, wanted) in [
        (
            "options",
            !question.options.is_empty(),
            uses(&[Choose, Order]),
        ),
        ("answers", !question.answers.is_empty(), uses(&[Choose])),
        ("at", question.at.is_some(), uses(&[Line])),
        ("lines", !question.lines.is_empty(), uses(&[Line])),
        ("files", !question.files.is_empty(), uses(&[File])),
        ("parts", !question.parts.is_empty(), uses(&[Part])),
    ] {
        assert_eq!(filled, wanted, "{what}: `{name}` of a {:?}", question.kind);
    }
    assert!(question.answers.len() < question.options.len().max(1));
    let parts = trail.stack.iter().flat_map(|stack| &stack.parts);
    let parts: BTreeSet<&str> = parts.map(|part| part.id.as_str()).collect();
    assert!(question.parts.iter().all(|id| parts.contains(id.as_str())));
}

/// A place inside a drawing's data is an anchor and nothing less, so the
/// server can find it and check it.
fn assert_drawing(atlas: &Atlas, data: &Value, what: &str) {
    match data {
        Value::Object(map) if map.contains_key("file") => {
            assert_anchor(atlas, &read(data), what);
        }
        Value::Object(map) => {
            for value in map.values() {
                assert_drawing(atlas, value, what);
            }
        }
        Value::Array(items) => {
            for item in items {
                assert_drawing(atlas, item, what);
            }
        }
        Value::String(text) => {
            let symbols = atlas.files.iter().flat_map(|file| &file.symbols);
            assert!(
                !symbols.into_iter().any(|symbol| symbol.id.as_str() == text),
                "{what}: `{text}` stands on its own in a drawing"
            );
        }
        _ => {}
    }
}

fn assert_chapter(atlas: &Atlas, trail: &Trail, chapter: &Chapter) {
    let what = &chapter.id;
    assert!(!chapter.stops.is_empty(), "{what}: a chapter has a stop");
    let flow = chapter.flow.as_ref().map(|id| {
        trail
            .flows
            .iter()
            .find(|flow| flow.id == *id)
            .unwrap_or_else(|| panic!("{what}: no flow `{id}`"))
    });
    assert_eq!(flow.is_some(), chapter.stage == StageKind::Flow, "{what}");
    assert!(chapter.stage != StageKind::Picture || trail.picture.is_some());
    assert!(chapter.stage != StageKind::Stack || trail.stack.is_some());
    for stop in &chapter.stops {
        let what = &stop.id;
        let asks = stop.asks.iter().flat_map(|ask| &ask.proof);
        for anchor in stop.parts.iter().chain(&stop.code).chain(asks) {
            assert_anchor(atlas, anchor, what);
        }
        if let Some(question) = &stop.question {
            assert_question(atlas, trail, question, what);
            assert!(
                question.kind != QuestionKind::Part
                    || (chapter.stage == StageKind::Stack && stop.drawing.is_none()),
                "{what}: the stack is on the stage when a part of it is asked for"
            );
        }
        assert_eq!(stop.step.is_some(), flow.is_some(), "{what}: its step");
        assert!(
            stop.around.is_none() || chapter.stage == StageKind::Near,
            "{what}: only a chapter of surroundings has a middle"
        );
        if let Some(drawing) = &stop.drawing {
            assert_drawing(atlas, &json!(drawing.data), what);
        }
        if let (Some(step), Some(flow)) = (&stop.step, flow) {
            assert!(flow.steps.iter().any(|s| s.id == *step), "{what}: `{step}`");
        }
        let boxes = trail.picture.iter().flat_map(|picture| &picture.boxes);
        let boxes: BTreeSet<&str> = boxes.map(|item| item.id.as_str()).collect();
        assert!(
            stop.boxes
                .iter()
                .all(|id| id == "*" || boxes.contains(id.as_str())),
            "{what}: its boxes are in the picture"
        );
    }
}

/// A trail names nothing that is not there.
#[test]
fn trail_fixtures_are_whole() {
    let atlas = atlas_fixture();
    for name in ["getTrail.json", "getTrail.written.json"] {
        let trail: Trail = read(&fixture(name).json());
        let mut stops = BTreeSet::new();
        for chapter in &trail.chapters {
            assert_chapter(&atlas, &trail, chapter);
            for stop in &chapter.stops {
                assert!(stops.insert(stop.id.as_str()), "{name}: two `{}`", stop.id);
            }
            assert!(
                !chapter.aside || chapter.author != trail.author,
                "{name}: `{}` is the trail's own",
                chapter.id
            );
        }
        for flow in &trail.flows {
            let actors: BTreeSet<&str> = flow.actors.iter().map(|a| a.id.as_str()).collect();
            let steps: BTreeSet<&str> = flow.steps.iter().map(|s| s.id.as_str()).collect();
            assert_eq!(
                steps.len(),
                flow.steps.len(),
                "{name}: a step's id is used twice"
            );
            for step in &flow.steps {
                assert!(actors.contains(step.from.as_str()) && actors.contains(step.to.as_str()));
                if let Some(anchor) = &step.at {
                    assert_anchor(&atlas, anchor, &step.id);
                }
                let known = |id: &String| trail.purposes.iter().any(|purpose| purpose.id == *id);
                assert!(step.purpose.iter().all(known), "{name}: `{}`", step.id);
            }
            assert!(
                !flow.ways.is_empty(),
                "{name}: a flow goes at least one way"
            );
            let ways = flow.ways.iter().map(|way| &way.steps);
            for listed in ways.chain(flow.phases.iter().map(|phase| &phase.steps)) {
                assert!(listed.iter().all(|id| steps.contains(id.as_str())));
            }
            for row in &flow.comparisons {
                assert_eq!(row.answers.len(), flow.ways.len(), "{}", row.question);
            }
        }
        for purpose in &trail.purposes {
            assert!(!purpose.code.is_empty());
            for anchor in &purpose.code {
                assert_anchor(&atlas, anchor, &purpose.id);
            }
        }
        let routes = trail.routes.iter().filter_map(|route| route.stops.as_ref());
        let starters = trail.starters.iter().map(|starter| &starter.stop);
        for stop in routes.flatten().chain(starters) {
            assert!(stops.contains(stop.as_str()), "{name}: no stop `{stop}`");
        }
    }

    let started: TrailProgress = read(&fixture("getTrailProgress.started.json").json());
    let trail: Trail = read(&fixture("getTrail.json").json());
    let stops: BTreeSet<&str> = trail
        .chapters
        .iter()
        .flat_map(|chapter| &chapter.stops)
        .map(|stop| stop.id.as_str())
        .collect();
    let answered = started.answers.iter().map(|answer| &answer.stop);
    for stop in started.read.iter().chain(answered).chain(&started.last) {
        assert!(stops.contains(stop.as_str()), "no stop `{stop}`");
    }
}

/// The kinds of drawings are open and their data is whatever the kind needs,
/// so a drawing this version does not know is kept as it is.
#[test]
fn a_drawing_of_an_unknown_kind_survives() {
    let text = json!({ "kind": "hologram", "data": { "depth": [1, null, "x"] } });
    let drawing: Drawing = read(&text);
    assert_eq!(json!(drawing), text);
}
