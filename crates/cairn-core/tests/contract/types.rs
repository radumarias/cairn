//! The Rust types and the spec say the same thing.

use std::collections::BTreeSet;

use cairn_core::api::{
    DiffStatus, Direction, DomainStatus, EXPORT_SCHEMA_VERSION, Event, GraphFilter,
};
use cairn_core::trail::{QuestionKind, StageKind, StageView, TrailAuthor, TrailDepth};
use cairn_core::{
    Area, Complexity, Confidence, Error, ErrorBody, ErrorCode, GRAPHIFY_INSTALL_COMMAND,
    GRAPHIFY_UPGRADE_COMMAND, HierarchyItem, HierarchyLevel, Node, NodeCategory, NodeId, NodeKind,
    PROGRESS_EXPORT_SCHEMA_VERSION, Path, PathKind, PlanProblemKind, ProgressExport, ProgressState,
    QuestionTemplate, Relation, SlotKind, Step, SummarySource,
};
use serde_json::{Value, json};

use crate::support::*;

#[test]
fn schema_examples_validate_and_round_trip() {
    let spec = spec();
    let all = schemas(&spec);
    for (name, _) in RUST_TYPES {
        let schema = all
            .get(*name)
            .unwrap_or_else(|| panic!("`{name}` has a Rust type but no schema"));
        let examples = schema["examples"]
            .as_array()
            .filter(|examples| !examples.is_empty())
            .unwrap_or_else(|| panic!("`{name}` needs an example to hold it to its Rust type"));
        for (i, example) in examples.iter().enumerate() {
            let what = format!("example {i} of `{name}`");
            validate(&spec, &schema_ref(name), example, &what);
            assert_round_trip(name, example, &what);
        }
    }
}

/// An example shows a property with a value or as `null`, not both, so each
/// property of an example is set to `null` in turn. Where the schema admits
/// the `null`, the Rust type must read it and write it back as `null`; where
/// the schema refuses it, the Rust type must refuse it too.
#[test]
fn schemas_and_rust_types_agree_on_null() {
    let spec = spec();
    let all = schemas(&spec);
    for (name, round_trip) in RUST_TYPES {
        let schema = &all[*name];
        let Some(properties) = schema["properties"].as_object() else {
            continue;
        };
        for field in properties.keys() {
            let mut example = schema["examples"][0].clone();
            example[field.as_str()] = Value::Null;
            let what = format!("`{name}` with `{field}` set to null");
            let admitted = violations(&spec, &schema_ref(name), &example, &what).is_empty();
            match round_trip(&example) {
                Ok(back) => {
                    assert!(
                        admitted,
                        "{what}: the Rust type reads it, but the schema refuses it"
                    );
                    assert_eq!(
                        back, example,
                        "{what}: the Rust type does not write the null back"
                    );
                }
                Err(e) => assert!(
                    !admitted,
                    "{what}: the schema admits it, but the Rust type refuses it: {e}"
                ),
            }
        }
    }
}

/// Compares the variants of a Rust enum with the `enum` list of its schema.
/// The inner `match` stops compiling when a variant is added to the Rust type
/// and not to the list here.
macro_rules! assert_enum_matches_spec {
    ($spec:expr, $schema:literal, $ty:ident { $($variant:ident),+ $(,)? }) => {{
        #[allow(dead_code)]
        fn exhaustive(value: $ty) {
            match value {
                $($ty::$variant => {})+
            }
        }
        let rust: Vec<Value> = [$($ty::$variant),+]
            .iter()
            .map(|variant| serde_json::to_value(variant).expect("an enum serialises"))
            .collect();
        assert_eq!(
            Value::Array(rust),
            schemas($spec)[$schema]["enum"],
            "the variants of `{}` and the enum of its schema differ",
            $schema
        );
    }};
}

#[test]
fn enums_match_spec() {
    let spec = &spec();
    assert_enum_matches_spec!(
        spec,
        "NodeKind",
        NodeKind {
            File,
            Module,
            Struct,
            Enum,
            Variant,
            Trait,
            Impl,
            Function,
            Method,
            Const,
            Type,
            Macro,
            Test,
            External,
            Unknown,
        }
    );
    assert_enum_matches_spec!(
        spec,
        "NodeCategory",
        NodeCategory {
            Code,
            Config,
            Docs,
            Infra,
            Data,
            Test,
        }
    );
    assert_enum_matches_spec!(
        spec,
        "Complexity",
        Complexity {
            Simple,
            Moderate,
            Complex,
        }
    );
    assert_enum_matches_spec!(
        spec,
        "SummarySource",
        SummarySource {
            DocComment,
            Graph,
            Agent,
        }
    );
    assert_enum_matches_spec!(
        spec,
        "DomainStatus",
        DomainStatus {
            Ready,
            Stale,
            AgentRequired,
        }
    );
    assert_enum_matches_spec!(spec, "DiffStatus", DiffStatus { Ready, GitRequired });
    assert_enum_matches_spec!(
        spec,
        "Confidence",
        Confidence {
            Extracted,
            Inferred,
            Ambiguous
        }
    );
    assert_enum_matches_spec!(
        spec,
        "HierarchyLevel",
        HierarchyLevel {
            System,
            Repo,
            Package,
            Module,
            File,
            Symbol,
        }
    );
    assert_enum_matches_spec!(spec, "Direction", Direction { In, Out, Both });
    assert_enum_matches_spec!(
        spec,
        "ErrorCode",
        ErrorCode {
            InvalidRequest,
            Unauthorized,
            NotFound,
            Internal,
            EngineMissing,
            EngineTooOld,
            GraphSchemaUnsupported,
            InvalidGraph,
        }
    );
    assert_enum_matches_spec!(
        spec,
        "PathKind",
        PathKind {
            Orientation,
            CoreAbstractions,
            FollowRequest,
            AreaDeepDive,
            Task,
            Plan,
        }
    );
    assert_enum_matches_spec!(
        spec,
        "PlanProblemKind",
        PlanProblemKind {
            Unreadable,
            TargetMissing,
            NoteOutdated,
        }
    );
    assert_enum_matches_spec!(
        spec,
        "SlotKind",
        SlotKind {
            Node,
            Step,
            Area,
            PathIntro
        }
    );
    assert_enum_matches_spec!(
        spec,
        "QuestionTemplate",
        QuestionTemplate {
            WhoCalls,
            Implements,
            DefinedIn,
            AffectedByChange,
        }
    );
    assert_enum_matches_spec!(
        spec,
        "ProgressState",
        ProgressState {
            Read,
            Passed,
            Failed,
            Stale,
        }
    );
    assert_enum_matches_spec!(spec, "TrailAuthor", TrailAuthor { Graph, Written });
    assert_enum_matches_spec!(
        spec,
        "StageKind",
        StageKind {
            Picture,
            Flow,
            Stack,
            Near,
            Map,
            Code,
            Own,
        }
    );
    assert_enum_matches_spec!(spec, "StageView", StageView { Diagram, Map, Code });
    assert_enum_matches_spec!(
        spec,
        "QuestionKind",
        QuestionKind {
            Choose,
            Order,
            Line,
            File,
            Part,
        }
    );
    assert_enum_matches_spec!(
        spec,
        "TrailDepth",
        TrailDepth {
            Overview,
            Learn,
            Deep
        }
    );

    assert_eq!(
        json!(Direction::default()),
        schemas(spec)["Direction"]["default"],
        "the default direction"
    );
}

#[test]
fn confidence_orders_from_weakest_to_strongest() {
    assert!(Confidence::Ambiguous < Confidence::Inferred);
    assert!(Confidence::Inferred < Confidence::Extracted);
}

/// The root of a tree is its topmost item, so the level of a system comes
/// before that of a repository, and the spec lists the levels in that order.
#[test]
fn levels_order_from_the_top_down() {
    use HierarchyLevel::{File, Module, Package, Repo, Symbol, System};
    let levels = [System, Repo, Package, Module, File, Symbol];
    assert!(levels.is_sorted(), "{levels:?}");
    assert_eq!(json!(System), json!("system"));
    assert_eq!(json!(levels), schemas(&spec())["HierarchyLevel"]["enum"]);
}

#[test]
fn complexity_orders_from_least_to_most() {
    assert!(Complexity::Simple < Complexity::Moderate);
    assert!(Complexity::Moderate < Complexity::Complex);
}

#[test]
fn categories_order_as_the_spec_lists_them() {
    let spec = spec();
    let listed: Vec<NodeCategory> = read(&schemas(&spec)["NodeCategory"]["enum"]);
    assert!(
        listed.is_sorted(),
        "`HierarchyItem.counts` is in the order of `NodeCategory`: {listed:?}"
    );
}

/// JSON written before the workspace fields existed still reads, and each
/// field takes its documented empty value. Writing always includes them, so
/// the spec keeps every property required.
#[test]
fn a_document_without_the_workspace_fields_still_reads() {
    let spec = spec();
    let all = schemas(&spec);
    // Each field the workspace added, and what it is when a document leaves
    // it out.
    let added = [
        ("Node", "category", json!("code")),
        ("Node", "complexity", Value::Null),
        ("Node", "summary", Value::Null),
        ("HierarchyItem", "counts", json!([])),
        ("Area", "summary", Value::Null),
        ("Area", "complexity", Value::Null),
    ];
    for (name, field, empty) in added {
        let schema = &all[name];
        assert!(
            schema["required"]
                .as_array()
                .is_some_and(|required| required.contains(&json!(field))),
            "`{name}.{field}` is always written"
        );
        let mut old = schema["examples"][0].clone();
        let shown = old
            .as_object_mut()
            .expect("an example of an object schema is an object")
            .remove(field);
        assert!(shown.is_some(), "example 0 of `{name}` shows `{field}`");
        let back = rust_type(name).expect("the schema has a Rust type")(&old)
            .unwrap_or_else(|e| panic!("`{name}` without `{field}` does not read: {e}"));
        assert_eq!(back[field], empty, "`{name}.{field}` when it is missing");
        validate(
            &spec,
            &schema_ref(name),
            &back,
            &format!("`{name}` read without `{field}` and written back"),
        );
    }
    assert_eq!(json!(NodeCategory::default()), json!("code"));

    // The same, as the types themselves see it.
    let node: Node = read(&json!({
        "id": "main_main", "label": "main()", "kind": "function", "file": "src/main.rs",
        "span": { "start": 3, "end": 5 }, "signature": "fn main()", "doc": null,
        "community": 0, "content_hash": null,
    }));
    assert_eq!(
        (node.category, node.complexity, node.summary),
        (NodeCategory::Code, None, None)
    );
    let item: HierarchyItem = read(&json!({
        "id": "repo", "level": "repo", "label": "pebble", "parent": null, "children": [],
        "node": null,
    }));
    assert!(item.counts.is_empty());
    let area: Area = read(&json!({
        "id": "area:serving", "name": "server and router", "members": [], "size": 0,
        "cohesion": 0.0, "hubs": [],
    }));
    assert_eq!((area.summary, area.complexity), (None, None));
}

/// JSON written before systems existed still reads, as the summary of one
/// repository: it lists no repositories. Writing always includes the list,
/// so the spec keeps the property required.
#[test]
fn a_document_without_the_system_fields_still_reads() {
    let spec = spec();
    let schema = &schemas(&spec)["RepoSummary"];
    assert!(
        schema["required"]
            .as_array()
            .is_some_and(|required| required.contains(&json!("repos"))),
        "`RepoSummary.repos` is always written"
    );
    let examples = schema["examples"].as_array().expect("examples is a list");
    assert!(
        examples.iter().any(|example| example["repos"] != json!([])),
        "an example of `RepoSummary` shows a system"
    );
    for (i, example) in examples.iter().enumerate() {
        let mut old = example.clone();
        let shown = old
            .as_object_mut()
            .expect("an example of an object schema is an object")
            .remove("repos");
        assert!(
            shown.is_some(),
            "example {i} of `RepoSummary` shows `repos`"
        );
        let back = rust_type("RepoSummary").expect("the schema has a Rust type")(&old)
            .unwrap_or_else(|e| panic!("`RepoSummary` without `repos` does not read: {e}"));
        assert_eq!(back["repos"], json!([]), "`repos` when it is missing");
        validate(
            &spec,
            &schema_ref("RepoSummary"),
            &back,
            "`RepoSummary` read without `repos` and written back",
        );
    }
}

/// JSON written before plans existed still reads: a step has no note and a
/// path no problems. Writing always includes both, so the spec keeps every
/// property required.
#[test]
fn a_document_without_the_plan_fields_still_reads() {
    let spec = spec();
    let all = schemas(&spec);
    for (name, field, empty) in [
        ("Step", "note", Value::Null),
        ("Path", "problems", json!([])),
    ] {
        let schema = &all[name];
        assert!(
            schema["required"]
                .as_array()
                .is_some_and(|required| required.contains(&json!(field))),
            "`{name}.{field}` is always written"
        );
        let examples = schema["examples"].as_array().expect("examples is a list");
        assert!(
            examples.iter().any(|example| example[field] != empty),
            "an example of `{name}` shows `{field}` with a value"
        );
        for (i, example) in examples.iter().enumerate() {
            let mut old = example.clone();
            let shown = old
                .as_object_mut()
                .expect("an example of an object schema is an object")
                .remove(field);
            assert!(shown.is_some(), "example {i} of `{name}` shows `{field}`");
            let back = rust_type(name).expect("the schema has a Rust type")(&old)
                .unwrap_or_else(|e| panic!("`{name}` without `{field}` does not read: {e}"));
            assert_eq!(back[field], empty, "`{name}.{field}` when it is missing");
            validate(
                &spec,
                &schema_ref(name),
                &back,
                &format!("`{name}` read without `{field}` and written back"),
            );
        }
    }

    // The same, as the types themselves see it, on a path as a build before
    // plans wrote it.
    let path: Path = read(&json!({
        "id": "follow-request", "kind": "follow_request", "title": "Follow a request",
        "steps": [{
            "id": "follow-request/1", "title": "Execution starts in main",
            "focus": ["main_main"], "source": null,
            "slot": { "kind": "node", "id": "main_main" }, "checkpoint": null, "minutes": 1,
        }],
    }));
    assert!(path.problems.is_empty());
    let [Step { note: None, .. }] = path.steps.as_slice() else {
        panic!("one step, with no note: {:?}", path.steps);
    };
}

/// A filter that is misspelt or cut short must not read as "keep everything":
/// what the schema refuses in a request body, the Rust type refuses too.
#[test]
fn a_graph_filter_with_a_missing_or_unknown_list_is_refused() {
    let spec = spec();
    let whole = json!(GraphFilter::default());
    validate(
        &spec,
        &schema_ref("GraphFilter"),
        &whole,
        "the default filter",
    );
    assert_eq!(read::<GraphFilter>(&whole), GraphFilter::default());

    let mut misspelt = whole.clone();
    misspelt["kind"] = json!(["function"]);
    let mut short = whole.clone();
    short
        .as_object_mut()
        .expect("a filter is an object")
        .remove("areas");
    for (body, what) in [(misspelt, "an unknown list"), (short, "a missing list")] {
        assert!(
            !violations(&spec, &schema_ref("GraphFilter"), &body, what).is_empty(),
            "the schema refuses a filter with {what}"
        );
        assert!(
            serde_json::from_value::<GraphFilter>(body).is_err(),
            "the Rust type refuses a filter with {what}"
        );
    }
}

#[test]
fn the_export_version_is_the_one_in_the_spec() {
    let spec = spec();
    let export = &schemas(&spec)["GraphExport"];
    assert_eq!(
        export["examples"][0]["schema_version"],
        json!(EXPORT_SCHEMA_VERSION)
    );
    let said = export["properties"]["schema_version"]["description"]
        .as_str()
        .expect("schema_version is described");
    assert!(
        said.contains(&format!("`{EXPORT_SCHEMA_VERSION}` today")),
        "the description names the current version: {said}"
    );
}

#[test]
fn the_progress_export_version_is_the_one_in_the_spec() {
    let spec = spec();
    let export = &schemas(&spec)["ProgressExport"];
    assert_eq!(
        export["examples"][0]["schema_version"],
        json!(PROGRESS_EXPORT_SCHEMA_VERSION)
    );
    let said = export["properties"]["schema_version"]["description"]
        .as_str()
        .expect("schema_version is described");
    assert!(
        said.contains(&format!("`{PROGRESS_EXPORT_SCHEMA_VERSION}` today")),
        "the description names the current version: {said}"
    );
}

/// An export is a file that goes from one build to another. A document cut
/// short is not an export, so nothing in it is defaulted, neither in the
/// export nor in a record; a property a later build adds does not stop this
/// one from reading the rest.
#[test]
fn a_progress_export_needs_every_property_and_tolerates_a_new_one() {
    let spec = spec();
    let whole = schemas(&spec)["ProgressExport"]["examples"][0].clone();
    assert!(serde_json::from_value::<ProgressExport>(whole.clone()).is_ok());
    let fields = |object: &Value| -> Vec<String> {
        let object = object.as_object().expect("an object");
        object.keys().cloned().collect()
    };
    let record = &whole["progress"][0];
    assert!(
        !record["content_hash"].is_null(),
        "the first record of the example shows a hash"
    );
    // Each property of the export, then each property of a record, removed.
    let mut cut = Vec::new();
    for field in fields(&whole) {
        let mut short = whole.clone();
        short.as_object_mut().expect("an object").remove(&field);
        cut.push((format!("`{field}`"), short));
    }
    for field in fields(record) {
        let mut short = whole.clone();
        let record = short["progress"][0].as_object_mut().expect("an object");
        record.remove(&field);
        cut.push((format!("`{field}` in a record"), short));
    }
    assert_eq!(cut.len(), 8, "four properties, and four in a record");
    for (what, short) in cut {
        assert!(
            !violations(&spec, &schema_ref("ProgressExport"), &short, &what).is_empty(),
            "the schema refuses an export without {what}"
        );
        assert!(
            serde_json::from_value::<ProgressExport>(short).is_err(),
            "the Rust type refuses an export without {what}"
        );
    }

    // A version this build does not know is refused, and the version is
    // what the error is about, also when the file is cut short as well.
    let mut newer = whole.clone();
    newer["schema_version"] = json!(PROGRESS_EXPORT_SCHEMA_VERSION + 1);
    let mut newer_and_short = newer.clone();
    newer_and_short
        .as_object_mut()
        .expect("an object")
        .remove("progress");
    for file in [newer, newer_and_short] {
        let refused = serde_json::from_value::<ProgressExport>(file)
            .expect_err("a version this build does not know is refused");
        assert!(
            refused.to_string().contains("version"),
            "the error names the version: {refused}"
        );
    }

    // The schema describes what a build writes, so it has no place for a
    // property it does not know. A reader passes one over.
    let mut later = whole.clone();
    later["added_later"] = json!(true);
    later["progress"][0]["added_later"] = json!(true);
    let read: ProgressExport =
        serde_json::from_value(later).expect("an unknown property is passed over");
    assert_eq!(json!(read), whole);
}

#[test]
fn ids_and_relations_are_kept_verbatim() {
    let raw = " Router<S>::route / (impl #2)\t";
    let id = NodeId::new(raw);
    assert_eq!(id.as_str(), raw);
    assert_eq!(id.to_string(), raw);
    assert_eq!(json!(id), json!(raw));
    assert_eq!(read::<NodeId>(&json!(raw)), id);

    let unseen: Relation = read(&json!("decorates"));
    assert_eq!(unseen.as_str(), "decorates");
    assert_eq!(json!(Relation::new(Relation::CALLS)), json!("calls"));
}

#[test]
fn an_absent_value_is_written_as_null() {
    let node = Node {
        id: NodeId::new("std_collections_hashmap"),
        label: "HashMap".to_owned(),
        kind: NodeKind::External,
        file: None,
        span: None,
        signature: None,
        doc: None,
        community: None,
        content_hash: None,
        category: NodeCategory::Code,
        complexity: None,
        summary: None,
    };
    let written = json!(node);
    for field in [
        "file",
        "span",
        "signature",
        "doc",
        "community",
        "content_hash",
        "complexity",
        "summary",
    ] {
        assert_eq!(written.get(field), Some(&Value::Null), "`{field}`");
    }
}

#[test]
fn events_are_named_after_their_type() {
    let spec = spec();
    let event = &schemas(&spec)["Event"];
    let mapping = event["discriminator"]["mapping"]
        .as_object()
        .expect("Event has a discriminator mapping");
    assert_eq!(
        mapping.len(),
        event["oneOf"].as_array().map_or(0, Vec::len),
        "each kind of event is in the discriminator mapping"
    );
    // Stops compiling when a kind of event is added to the Rust type and not
    // to the list below.
    #[allow(dead_code)]
    fn exhaustive(event: Event) {
        match event {
            Event::UpdateStarted { .. }
            | Event::GraphUpdated { .. }
            | Event::UpdateFailed { .. } => {}
        }
    }
    let events = [
        Event::UpdateStarted { files: Vec::new() },
        Event::GraphUpdated {
            changed: Vec::new(),
        },
        Event::UpdateFailed {
            message: String::new(),
        },
    ];
    let names: BTreeSet<&str> = events.iter().map(Event::name).collect();
    assert_eq!(
        names,
        mapping.keys().map(String::as_str).collect(),
        "the Rust events and the kinds of event in the spec"
    );
    for event in &events {
        assert_eq!(json!(event)["type"], event.name());
        let kind = mapping[event.name()]
            .as_str()
            .expect("a mapping entry is a reference");
        let target = resolve(&spec, kind).expect("the mapping resolves");
        assert_eq!(target["properties"]["type"]["const"], event.name());
    }
}

#[test]
fn error_codes_and_statuses_match_spec() {
    let spec = spec();
    let schema = &schemas(&spec)["ErrorCode"];
    let errors = sample_errors();
    let codes: Vec<Value> = errors.iter().map(|error| json!(error.code())).collect();
    assert_eq!(
        Value::Array(codes),
        schema["enum"],
        "one sample error for each code, in the order of the spec"
    );

    // The table in the schema's description is the documented status of each code.
    let table = schema["description"]
        .as_str()
        .expect("ErrorCode is described");
    for error in &errors {
        let code = code_name(error.code());
        let row = table
            .lines()
            .find(|line| line.starts_with(&format!("| `{code}` |")))
            .unwrap_or_else(|| panic!("`{code}` has no row in the ErrorCode table"));
        let status = row.split('|').nth(2).map(str::trim);
        assert_eq!(
            status,
            Some(error.code().http_status().to_string().as_str()),
            "the HTTP status of `{code}`"
        );
        let body = ErrorBody::from(error);
        assert_eq!((body.code, body.message), (error.code(), error.to_string()));
    }
}

#[test]
fn engine_errors_say_how_to_get_a_supported_graphify() {
    assert_eq!(
        GRAPHIFY_INSTALL_COMMAND,
        "uv tool install \"graphifyy>=0.9.128,<0.10\""
    );
    assert_eq!(
        GRAPHIFY_UPGRADE_COMMAND,
        "uv tool install --force \"graphifyy>=0.9.128,<0.10\""
    );
    let missing = Error::EngineMissing.to_string();
    assert!(missing.contains(GRAPHIFY_INSTALL_COMMAND), "`{missing}`");

    // Installing again leaves an old version in place, so the hint differs.
    let too_old = Error::EngineTooOld {
        found: "0.9.100".to_owned(),
        required: ">=0.9.128, <0.10".to_owned(),
    }
    .to_string();
    assert!(too_old.contains(GRAPHIFY_UPGRADE_COMMAND), "`{too_old}`");
    assert!(too_old.contains("0.9.100") && too_old.contains(">=0.9.128, <0.10"));
}

#[test]
fn containment_relations_are_contains_method_and_case_of() {
    for (r, want) in [
        (Relation::CONTAINS, true),
        (Relation::METHOD, true),
        (Relation::CASE_OF, true),
        (Relation::CALLS, false),
        (Relation::REFERENCES, false),
        (Relation::SAME_TYPE_AS, false),
        (Relation::CRATE_DEPENDS_ON, false),
        ("something_new", false),
    ] {
        assert_eq!(Relation::new(r).is_containment(), want, "{r}");
    }
}

/// Each relation Cairn knows by name, in graphify's spelling.
const KNOWN_RELATIONS: [&str; 10] = [
    Relation::CONTAINS,
    Relation::METHOD,
    Relation::CALLS,
    Relation::IMPORTS_FROM,
    Relation::REFERENCES,
    Relation::IMPLEMENTS,
    Relation::INHERITS,
    Relation::CASE_OF,
    Relation::SAME_TYPE_AS,
    Relation::CRATE_DEPENDS_ON,
];

/// `same_type_as` says that two types are alike, so it has no direction and
/// is never followed as a dependency. Every other relation leads from its
/// source to its target: a dependency between packages, and a relation Cairn
/// has not seen before, too.
#[test]
fn same_type_as_is_the_one_relation_with_no_direction() {
    assert_eq!(Relation::SAME_TYPE_AS, "same_type_as");
    assert_eq!(Relation::CRATE_DEPENDS_ON, "crate_depends_on");
    for relation in KNOWN_RELATIONS.into_iter().chain(["something_new"]) {
        assert_eq!(
            Relation::new(relation).is_undirected(),
            relation == Relation::SAME_TYPE_AS,
            "{relation}"
        );
    }
    // It is read from JSON like any other relation, and is not containment:
    // the two predicates name different edges to leave out.
    let read: Relation = read(&json!("same_type_as"));
    assert!(read.is_undirected() && !read.is_containment());
}

/// The spec names each relation that has a constant, so a reader of the spec
/// alone knows the words a client can meet.
#[test]
fn the_spec_names_every_known_relation() {
    let spec = spec();
    let said = schemas(&spec)["Relation"]["description"]
        .as_str()
        .expect("Relation is described");
    for relation in KNOWN_RELATIONS {
        assert!(
            said.contains(&format!("`{relation}`")),
            "the description of `Relation` does not name `{relation}`"
        );
    }
}

/// A repository's name is the first segment of every file path of it, so the
/// spec admits only one plain segment: no `/`, no `..`, nothing that differs
/// by case alone.
#[test]
fn a_repository_name_is_one_plain_path_segment() {
    let spec = spec();
    let name_schema = &schemas(&spec)["RepoEntry"]["properties"]["name"];
    let admits = |name: &str| violations(&spec, name_schema, &json!(name), name).is_empty();
    for good in [
        "core",
        "cli",
        "notes-core",
        "a",
        "v2.api",
        "x_y",
        "9lives",
        "console",
        "com10",
        "nul-x",
    ] {
        assert!(admits(good), "`{good}` is a repository name");
    }
    let too_long = "a".repeat(65);
    for bad in [
        "",
        ".",
        "..",
        "libs/core",
        "a\\b",
        "Core",
        "-x",
        "_x",
        ".x",
        "x.",
        "a b",
        "con",
        "nul.txt",
        "com1",
        "lpt9.x",
        too_long.as_str(),
    ] {
        assert!(!admits(bad), "`{bad}` is not a repository name");
    }
}

/// A repository entry says what belongs to the repository and nothing about
/// where it is: a new field is a decision, not an accident (R2, R3).
#[test]
fn a_repository_entry_has_no_field_for_where_it_is() {
    let spec = spec();
    let fields: BTreeSet<&str> = schemas(&spec)["RepoEntry"]["properties"]
        .as_object()
        .expect("RepoEntry has properties")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        fields,
        BTreeSet::from(["name", "item", "readme", "areas", "entry_points"]),
        "RepoEntry changed its fields: no field may say where a repository is on the machine"
    );
}
