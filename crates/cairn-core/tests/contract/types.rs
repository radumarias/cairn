//! The Rust types and the spec say the same thing.

use std::collections::BTreeSet;

use cairn_core::api::{Direction, Event};
use cairn_core::{
    Confidence, Error, ErrorBody, ErrorCode, GRAPHIFY_INSTALL_COMMAND, GRAPHIFY_UPGRADE_COMMAND,
    HierarchyLevel, Node, NodeId, NodeKind, PathKind, ProgressState, QuestionTemplate, Relation,
    SlotKind,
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
    };
    let written = json!(node);
    for field in [
        "file",
        "span",
        "signature",
        "doc",
        "community",
        "content_hash",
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
    assert_eq!(GRAPHIFY_INSTALL_COMMAND, "uv tool install graphifyy");
    assert_eq!(GRAPHIFY_UPGRADE_COMMAND, "uv tool upgrade graphifyy");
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
    use cairn_core::Relation;
    for (r, want) in [
        (Relation::CONTAINS, true),
        (Relation::METHOD, true),
        (Relation::CASE_OF, true),
        (Relation::CALLS, false),
        (Relation::REFERENCES, false),
        ("something_new", false),
    ] {
        assert_eq!(Relation::new(r).is_containment(), want, "{r}");
    }
}
