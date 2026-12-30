//! Loads the spec and the fixtures, and checks JSON against the spec and
//! against the Rust types.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path as FsPath, PathBuf};

use cairn_core::api::{
    DiffOverlay, DiffStatus, Direction, DomainStatus, DomainView, Event, GraphExport, GraphFilter,
    GraphStats, HierarchyView, NodeDetail, RepoEntry, RepoSummary, SearchResults, SourceSlice,
    Subgraph, Trace,
};
use cairn_core::atlas::{
    Atlas, AtlasFile, AtlasGroup, AtlasLayer, AtlasLinks, AtlasSymbol, IdeaMark, LanguageIdeas,
};
use cairn_core::trail::{
    Anchor, Chapter, ChapterSheet, Drawing, ExplainBack, FlowActor, FlowComparison, FlowPhase,
    FlowWay, LanguageNote, Picture, PictureArrow, PictureBox, PictureZone, PreparedAnswer, Purpose,
    QuestionKind, Stack, StackPart, StackUse, StageKind, StageView, Starter, Stop, StopQuestion,
    Trail, TrailAnswer, TrailAuthor, TrailDepth, TrailFlow, TrailNote, TrailProblem, TrailProgress,
    TrailRoute, TrailStep, Trap, UnseenLink,
};
use cairn_core::{
    Area, AreaId, CategoryCount, Checkpoint, Citation, Complexity, Confidence, Domain, DomainFlow,
    DomainId, Edge, Error, ErrorBody, ErrorCode, FlowId, FlowStep, HierarchyId, HierarchyItem,
    HierarchyLevel, Link, Narration, NarrationSlot, Node, NodeCategory, NodeId, NodeKind, Path,
    PathId, PathKind, PlanProblem, PlanProblemKind, Progress, ProgressExport, ProgressState,
    QuestionTemplate, Relation, Sentence, SlotKind, SourceSpan, Span, Step, StepId, Summary,
    SummarySource,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

pub(crate) fn repo_root() -> PathBuf {
    FsPath::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub(crate) fn spec() -> Value {
    let path = repo_root().join("api/openapi.yaml");
    let text = fs::read_to_string(&path).expect("api/openapi.yaml is readable");
    serde_yaml_ng::from_str(&text).expect("api/openapi.yaml is valid YAML")
}

pub(crate) fn schemas(spec: &Value) -> &serde_json::Map<String, Value> {
    spec["components"]["schemas"]
        .as_object()
        .expect("components.schemas is a map")
}

/// Every operation in the spec, by `operationId`.
pub(crate) fn operations(spec: &Value) -> BTreeMap<&str, &Value> {
    const METHODS: [&str; 5] = ["get", "put", "post", "patch", "delete"];
    let mut found = BTreeMap::new();
    for (path, item) in spec["paths"].as_object().expect("paths is a map") {
        for (method, operation) in item.as_object().expect("a path item is a map") {
            assert!(
                METHODS.contains(&method.as_str()),
                "{path}: unexpected key `{method}`"
            );
            let id = operation["operationId"]
                .as_str()
                .unwrap_or_else(|| panic!("{method} {path}: no operationId"));
            let earlier = found.insert(id, operation);
            assert!(earlier.is_none(), "operationId `{id}` is used twice");
        }
    }
    found
}

/// Follows a local reference such as `#/components/schemas/Node`.
pub(crate) fn resolve<'a>(spec: &'a Value, reference: &str) -> Option<&'a Value> {
    spec.pointer(reference.strip_prefix('#')?)
}

/// The value itself, or what its `$ref` points at.
pub(crate) fn deref<'a>(spec: &'a Value, value: &'a Value) -> &'a Value {
    match value.get("$ref").and_then(Value::as_str) {
        Some(reference) => {
            resolve(spec, reference).unwrap_or_else(|| panic!("`{reference}` does not resolve"))
        }
        None => value,
    }
}

/// The name in a `#/components/schemas/<name>` reference.
pub(crate) fn schema_name(schema: &Value) -> Option<&str> {
    schema
        .get("$ref")?
        .as_str()?
        .strip_prefix("#/components/schemas/")
}

/// The schema of an operation's `200` response and its media type.
pub(crate) fn success_schema<'a>(spec: &'a Value, operation: &'a Value) -> (&'a str, &'a Value) {
    let content = deref(spec, &operation["responses"]["200"])["content"]
        .as_object()
        .expect("a 200 response has content");
    let (media, body) = content.iter().next().expect("a 200 response has a body");
    (media, &body["schema"])
}

pub(crate) fn request_schema(operation: &Value) -> Option<&Value> {
    operation.pointer("/requestBody/content/application~1json/schema")
}

/// Every local reference in a value, with where it stands. Examples are data,
/// not structure, so they are skipped.
pub(crate) fn collect_refs(value: &Value, at: &str, out: &mut Vec<(String, String)>) {
    match value {
        Value::String(text) if text.starts_with("#/") => out.push((at.to_owned(), text.clone())),
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                collect_refs(item, &format!("{at}/{i}"), out);
            }
        }
        Value::Object(map) => {
            for (key, item) in map.iter().filter(|(key, _)| *key != "examples") {
                collect_refs(item, &format!("{at}/{key}"), out);
            }
        }
        _ => {}
    }
}

/// Every local reference a value reaches, through any number of references.
/// A component that only other unused components refer to is not reached.
pub(crate) fn reachable_refs(spec: &Value, start: &Value) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut queue = Vec::new();
    collect_refs(start, "", &mut queue);
    while let Some((_, reference)) = queue.pop() {
        if !seen.insert(reference.clone()) {
            continue;
        }
        let target = resolve(spec, &reference).expect("references resolve");
        collect_refs(target, "", &mut queue);
    }
    seen
}

/// The names of the component schemas a value reaches, through any number of
/// references.
pub(crate) fn schema_closure(spec: &Value, start: &Value) -> BTreeSet<String> {
    reachable_refs(spec, start)
        .iter()
        .filter_map(|reference| reference.strip_prefix("#/components/schemas/"))
        .map(str::to_owned)
        .collect()
}

pub(crate) fn is_unstable(value: &Value) -> bool {
    value.get("x-unstable") == Some(&Value::Bool(true))
}

/// Whether a schema declares an object itself, instead of referring to one.
pub(crate) fn declares_object(schema: &Value) -> bool {
    let typed = match &schema["type"] {
        Value::String(name) => name == "object",
        Value::Array(names) => names.iter().any(|name| name == "object"),
        _ => false,
    };
    typed || schema.get("properties").is_some()
}

/// The places inside a schema where an object is declared inline. The schema
/// itself may be an object; whatever it holds must refer to a named schema,
/// because the checks on fields read the named schemas only.
pub(crate) fn inline_objects(schema: &Value, at: &str, out: &mut Vec<String>) {
    const ONE: [&str; 10] = [
        "items",
        "additionalProperties",
        "contains",
        "not",
        "if",
        "then",
        "else",
        "propertyNames",
        "unevaluatedItems",
        "unevaluatedProperties",
    ];
    const LIST: [&str; 4] = ["oneOf", "anyOf", "allOf", "prefixItems"];
    const MAP: [&str; 4] = [
        "properties",
        "patternProperties",
        "$defs",
        "dependentSchemas",
    ];
    let mut visit = |child: &Value, at: String| {
        if declares_object(child) {
            out.push(at.clone());
        }
        inline_objects(child, &at, out);
    };
    for key in ONE {
        if let Some(child) = schema.get(key).filter(|child| child.is_object()) {
            visit(child, format!("{at}/{key}"));
        }
    }
    for key in LIST {
        for (i, child) in schema[key].as_array().into_iter().flatten().enumerate() {
            visit(child, format!("{at}/{key}/{i}"));
        }
    }
    for key in MAP {
        for (name, child) in schema[key].as_object().into_iter().flatten() {
            visit(child, format!("{at}/{key}/{name}"));
        }
    }
}

/// One file under `fixtures/api/`, read from its name.
pub(crate) struct Fixture {
    pub(crate) name: String,
    path: PathBuf,
    pub(crate) kind: FixtureKind,
}

pub(crate) enum FixtureKind {
    /// `<operationId>.json` or `<operationId>.<variant>.json`.
    Response { operation: String },
    /// `<operationId>.request.json`.
    Request { operation: String },
    /// `<operationId>.sse`.
    Stream { operation: String },
    /// `error.<code>.json`.
    Error { code: String },
}

pub(crate) fn fixtures() -> Vec<Fixture> {
    let dir = repo_root().join("fixtures/api");
    let mut found: Vec<Fixture> = fs::read_dir(&dir)
        .expect("fixtures/api exists")
        .filter_map(|entry| {
            let path = entry.expect("fixtures/api is listable").path();
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .expect("fixture names are UTF-8")
                .to_owned();
            // A hidden file, such as the `.DS_Store` that macOS leaves behind,
            // is not a fixture.
            if name.starts_with('.') {
                return None;
            }
            let parts: Vec<&str> = name.split('.').collect();
            let kind = match parts.as_slice() {
                ["error", code, "json"] => FixtureKind::Error {
                    code: (*code).to_owned(),
                },
                [operation, "request", "json"] => FixtureKind::Request {
                    operation: (*operation).to_owned(),
                },
                [operation, "json"] | [operation, _, "json"] => FixtureKind::Response {
                    operation: (*operation).to_owned(),
                },
                [operation, "sse"] => FixtureKind::Stream {
                    operation: (*operation).to_owned(),
                },
                _ => panic!(
                    "fixtures/api/{name}: the name does not follow the table in api/openapi.yaml"
                ),
            };
            Some(Fixture { name, path, kind })
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// The fixture with this file name.
pub(crate) fn fixture(name: &str) -> Fixture {
    fixtures()
        .into_iter()
        .find(|fixture| fixture.name == name)
        .unwrap_or_else(|| panic!("fixtures/api/{name} is missing"))
}

impl Fixture {
    pub(crate) fn text(&self) -> String {
        fs::read_to_string(&self.path).expect("a fixture is readable")
    }

    pub(crate) fn json(&self) -> Value {
        serde_json::from_str(&self.text())
            .unwrap_or_else(|e| panic!("fixtures/api/{}: not JSON: {e}", self.name))
    }

    /// The `event` and `data` fields of each event in a server-sent event
    /// stream. Comment lines are skipped.
    pub(crate) fn events(&self) -> Vec<(String, Value)> {
        // A checkout can turn line feeds into CRLF; the blank line between
        // two events must still be found, or only the first event is read.
        let text = self.text().replace("\r\n", "\n");
        let mut events = Vec::new();
        for block in text.split("\n\n") {
            let field = |name: &str| {
                block
                    .lines()
                    .find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
            };
            let (Some(event), Some(data)) = (field("event"), field("data")) else {
                assert!(
                    block.lines().all(|line| line.starts_with(':')),
                    "fixtures/api/{}: an event needs `event` and `data`:\n{block}",
                    self.name
                );
                continue;
            };
            let data = serde_json::from_str(data)
                .unwrap_or_else(|e| panic!("fixtures/api/{}: data is not JSON: {e}", self.name));
            events.push((event.to_owned(), data));
        }
        events
    }
}

/// What is wrong with `instance` under a schema taken from the spec; nothing
/// when it matches. The schema can refer to any component schema.
pub(crate) fn violations(
    spec: &Value,
    schema: &Value,
    instance: &Value,
    what: &str,
) -> Vec<String> {
    let root = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "allOf": [schema],
        "components": { "schemas": spec["components"]["schemas"] },
    });
    let validator = jsonschema::options()
        .with_draft(jsonschema::Draft::Draft202012)
        .build(&root)
        .unwrap_or_else(|e| panic!("{what}: the schema does not compile: {e}"));
    validator
        .iter_errors(instance)
        .map(|e| format!("  at `{}`: {e}", e.instance_path()))
        .collect()
}

/// Checks `instance` against a schema taken from the spec.
pub(crate) fn validate(spec: &Value, schema: &Value, instance: &Value, what: &str) {
    let errors = violations(spec, schema, instance, what);
    assert!(
        errors.is_empty(),
        "{what} does not match the spec:\n{}",
        errors.join("\n")
    );
}

/// Checks that a schema is itself a valid JSON Schema.
pub(crate) fn assert_valid_schema(schema: &Value, what: &str) {
    if let Err(e) = jsonschema::meta::validate(schema) {
        panic!("{what}: not a valid JSON Schema: {e}");
    }
}

pub(crate) fn schema_ref(name: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{name}") })
}

pub(crate) type RoundTrip = fn(&Value) -> serde_json::Result<Value>;

/// Reads a value as a `T` and writes it back.
pub(crate) fn through<T: DeserializeOwned + Serialize>(value: &Value) -> serde_json::Result<Value> {
    serde_json::to_value(T::deserialize(value)?)
}

/// The Rust type that carries each schema of the spec.
pub(crate) const RUST_TYPES: &[(&str, RoundTrip)] = &[
    ("NodeId", through::<NodeId>),
    ("HierarchyId", through::<HierarchyId>),
    ("AreaId", through::<AreaId>),
    ("DomainId", through::<DomainId>),
    ("FlowId", through::<FlowId>),
    ("PathId", through::<PathId>),
    ("StepId", through::<StepId>),
    ("Span", through::<Span>),
    ("NodeKind", through::<NodeKind>),
    ("NodeCategory", through::<NodeCategory>),
    ("Complexity", through::<Complexity>),
    ("SummarySource", through::<SummarySource>),
    ("Summary", through::<Summary>),
    ("Node", through::<Node>),
    ("Relation", through::<Relation>),
    ("Confidence", through::<Confidence>),
    ("Edge", through::<Edge>),
    ("HierarchyLevel", through::<HierarchyLevel>),
    ("CategoryCount", through::<CategoryCount>),
    ("HierarchyItem", through::<HierarchyItem>),
    ("Area", through::<Area>),
    ("Link", through::<Link<String>>),
    ("GraphStats", through::<GraphStats>),
    ("RepoEntry", through::<RepoEntry>),
    ("RepoSummary", through::<RepoSummary>),
    ("HierarchyView", through::<HierarchyView>),
    ("NodeDetail", through::<NodeDetail>),
    ("SourceSlice", through::<SourceSlice>),
    ("SearchResults", through::<SearchResults>),
    ("Subgraph", through::<Subgraph>),
    ("Trace", through::<Trace>),
    ("Direction", through::<Direction>),
    ("Domain", through::<Domain>),
    ("FlowStep", through::<FlowStep>),
    ("DomainFlow", through::<DomainFlow>),
    ("DomainStatus", through::<DomainStatus>),
    ("DomainView", through::<DomainView>),
    ("DiffStatus", through::<DiffStatus>),
    ("DiffOverlay", through::<DiffOverlay>),
    ("GraphFilter", through::<GraphFilter>),
    ("GraphExport", through::<GraphExport>),
    ("Event", through::<Event>),
    ("UpdateStarted", through::<Event>),
    ("GraphUpdated", through::<Event>),
    ("UpdateFailed", through::<Event>),
    ("ErrorCode", through::<ErrorCode>),
    ("ErrorBody", through::<ErrorBody>),
    ("PathKind", through::<PathKind>),
    ("SourceSpan", through::<SourceSpan>),
    ("SlotKind", through::<SlotKind>),
    ("NarrationSlot", through::<NarrationSlot>),
    ("QuestionTemplate", through::<QuestionTemplate>),
    ("Checkpoint", through::<Checkpoint>),
    ("Step", through::<Step>),
    ("PlanProblemKind", through::<PlanProblemKind>),
    ("PlanProblem", through::<PlanProblem>),
    ("Path", through::<Path>),
    ("Citation", through::<Citation>),
    ("Sentence", through::<Sentence>),
    ("Narration", through::<Narration>),
    ("ProgressState", through::<ProgressState>),
    ("Progress", through::<Progress>),
    ("ProgressExport", through::<ProgressExport>),
    ("AtlasLayer", through::<AtlasLayer>),
    ("AtlasGroup", through::<AtlasGroup>),
    ("AtlasSymbol", through::<AtlasSymbol>),
    ("AtlasFile", through::<AtlasFile>),
    ("AtlasLinks", through::<AtlasLinks>),
    ("Atlas", through::<Atlas>),
    ("IdeaMark", through::<IdeaMark>),
    ("LanguageIdeas", through::<LanguageIdeas>),
    ("Anchor", through::<Anchor>),
    ("TrailAuthor", through::<TrailAuthor>),
    ("StageKind", through::<StageKind>),
    ("StageView", through::<StageView>),
    ("QuestionKind", through::<QuestionKind>),
    ("StopQuestion", through::<StopQuestion>),
    ("PreparedAnswer", through::<PreparedAnswer>),
    ("Trap", through::<Trap>),
    ("LanguageNote", through::<LanguageNote>),
    ("DrawingData", through::<Value>),
    ("Drawing", through::<Drawing>),
    ("Stop", through::<Stop>),
    ("ExplainBack", through::<ExplainBack>),
    ("ChapterSheet", through::<ChapterSheet>),
    ("Chapter", through::<Chapter>),
    ("FlowActor", through::<FlowActor>),
    ("TrailStep", through::<TrailStep>),
    ("FlowWay", through::<FlowWay>),
    ("FlowPhase", through::<FlowPhase>),
    ("FlowComparison", through::<FlowComparison>),
    ("TrailFlow", through::<TrailFlow>),
    ("Purpose", through::<Purpose>),
    ("TrailRoute", through::<TrailRoute>),
    ("Starter", through::<Starter>),
    ("PictureBox", through::<PictureBox>),
    ("PictureZone", through::<PictureZone>),
    ("PictureArrow", through::<PictureArrow>),
    ("UnseenLink", through::<UnseenLink>),
    ("Picture", through::<Picture>),
    ("StackPart", through::<StackPart>),
    ("StackUse", through::<StackUse>),
    ("Stack", through::<Stack>),
    ("TrailProblem", through::<TrailProblem>),
    ("Trail", through::<Trail>),
    ("TrailDepth", through::<TrailDepth>),
    ("TrailAnswer", through::<TrailAnswer>),
    ("TrailNote", through::<TrailNote>),
    ("TrailProgress", through::<TrailProgress>),
];

pub(crate) fn rust_type(schema: &str) -> Option<RoundTrip> {
    RUST_TYPES
        .iter()
        .find(|(name, _)| *name == schema)
        .map(|(_, round_trip)| *round_trip)
}

/// The contract between a schema and its Rust type: the type reads the JSON
/// and writes back the very same JSON, so it has every field, under the same
/// name, in the same representation.
pub(crate) fn assert_round_trip(schema: &str, value: &Value, what: &str) {
    let round_trip =
        rust_type(schema).unwrap_or_else(|| panic!("{what}: no Rust type carries `{schema}`"));
    let back = round_trip(value)
        .unwrap_or_else(|e| panic!("{what}: does not read as the Rust type for `{schema}`: {e}"));
    assert_eq!(
        &back, value,
        "{what}: the Rust type for `{schema}` does not serialise to this JSON"
    );
}

pub(crate) fn read<T: DeserializeOwned>(value: &Value) -> T {
    T::deserialize(value).expect("the value was validated against the spec")
}

/// An error code as it is written on the wire, for example `not_found`.
pub(crate) fn code_name(code: ErrorCode) -> String {
    read(&json!(code))
}

/// One error of each kind, written the way the fixtures show it.
pub(crate) fn sample_errors() -> Vec<Error> {
    vec![
        Error::InvalidRequest("`limit` must be between 1 and 100".to_owned()),
        Error::Unauthorized,
        Error::NotFound("node `router_missing`".to_owned()),
        Error::Internal("the source file could not be read".to_owned()),
        Error::EngineMissing,
        Error::EngineTooOld {
            found: "0.9.100".to_owned(),
            required: ">=0.9.128, <0.10".to_owned(),
        },
        Error::GraphSchemaUnsupported {
            found: "2".to_owned(),
            supported: "1".to_owned(),
        },
        Error::InvalidGraph(
            "an edge names the node `router_gone`, which is not in the graph".to_owned(),
        ),
    ]
}
