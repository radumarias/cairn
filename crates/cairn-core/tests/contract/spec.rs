//! The spec is well formed: a linter for `api/openapi.yaml`.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::support::*;

#[test]
fn spec_has_the_required_top_level_parts() {
    let spec = spec();
    let version = spec["openapi"].as_str().expect("openapi is a string");
    assert!(
        version.starts_with("3.1."),
        "OpenAPI 3.1 is expected, found {version}"
    );
    for pointer in [
        "/info/title",
        "/info/version",
        "/info/description",
        "/info/license/identifier",
    ] {
        assert!(
            spec.pointer(pointer).is_some_and(Value::is_string),
            "`{pointer}` is missing"
        );
    }
    let servers = spec["servers"].as_array().expect("servers is a list");
    assert!(!servers.is_empty(), "a server is declared");
    for server in servers {
        let url = server["url"].as_str().expect("a server has a url");
        assert_eq!(
            url, "http://127.0.0.1:{port}/{token}",
            "the only server is the loopback one, with the token as the first path segment"
        );
    }
}

#[test]
fn spec_references_resolve_and_every_component_is_used() {
    let spec = spec();
    let mut refs = Vec::new();
    collect_refs(&spec, "", &mut refs);
    for (at, reference) in &refs {
        assert!(
            resolve(&spec, reference).is_some(),
            "{at}: `{reference}` does not resolve"
        );
    }
    // Used means reached from an operation. Two components that refer only to
    // each other, or a component only an unused one refers to, are not used.
    let used = reachable_refs(&spec, &spec["paths"]);
    let components = spec["components"].as_object().expect("components is a map");
    for (group, members) in components {
        for name in members
            .as_object()
            .expect("a component group is a map")
            .keys()
        {
            let reference = format!("#/components/{group}/{name}");
            assert!(
                used.contains(&reference),
                "`{reference}` is not reached from any operation"
            );
        }
    }
}

#[test]
fn spec_operations_are_complete() {
    let spec = spec();
    let tags: BTreeSet<&str> = spec["tags"]
        .as_array()
        .expect("tags is a list")
        .iter()
        .map(|tag| tag["name"].as_str().expect("a tag has a name"))
        .collect();
    for (id, operation) in operations(&spec) {
        assert!(
            id.starts_with(|c: char| c.is_ascii_lowercase())
                && id.chars().all(|c| c.is_ascii_alphanumeric()),
            "{id}: an operationId is camelCase; fixture files are named after it"
        );
        for key in ["summary", "description"] {
            assert!(operation[key].is_string(), "{id}: no {key}");
        }
        let own_tags = operation["tags"]
            .as_array()
            .unwrap_or_else(|| panic!("{id}: no tags"));
        assert_eq!(own_tags.len(), 1, "{id}: exactly one tag");
        let tag = own_tags[0].as_str().expect("a tag is a string");
        assert!(tags.contains(tag), "{id}: the tag `{tag}` is not declared");
        // The checks on the loopback server and on credentials read the top
        // level of the spec, so an operation may not override either.
        for key in ["servers", "security"] {
            assert!(
                operation.get(key).is_none(),
                "{id}: `{key}` is set once for the whole API, not for one operation"
            );
        }

        for parameter in operation["parameters"].as_array().into_iter().flatten() {
            let parameter = deref(&spec, parameter);
            let name = parameter["name"]
                .as_str()
                .unwrap_or_else(|| panic!("{id}: a parameter has no name"));
            assert_eq!(
                parameter["in"], "query",
                "{id}: `{name}` must be a query parameter; ids never travel in the path"
            );
            assert!(
                parameter["description"].is_string(),
                "{id}: `{name}` has no description"
            );
            assert!(
                parameter["schema"].is_object(),
                "{id}: `{name}` has no schema"
            );
            assert_valid_schema(&parameter["schema"], &format!("{id}: `{name}`"));
            let mut inline = Vec::new();
            inline_objects(&parameter["schema"], "", &mut inline);
            assert!(
                !declares_object(&parameter["schema"]) && inline.is_empty(),
                "{id}: `{name}` declares an object inline; refer to a named schema instead"
            );
            assert!(
                parameter["required"].is_boolean(),
                "{id}: `{name}` does not say whether it is required"
            );
        }

        let responses = operation["responses"]
            .as_object()
            .unwrap_or_else(|| panic!("{id}: no responses"));
        for status in ["200", "401", "default"] {
            assert!(
                responses.contains_key(status),
                "{id}: no `{status}` response"
            );
        }
        if operation.get("parameters").is_some() || operation.get("requestBody").is_some() {
            assert!(
                responses.contains_key("400"),
                "{id}: it takes input, which can be malformed, so it needs a `400` response"
            );
        }
        for (status, response) in responses {
            let response = deref(&spec, response);
            assert!(
                response["description"].is_string(),
                "{id} {status}: no description"
            );
            let content = response["content"]
                .as_object()
                .unwrap_or_else(|| panic!("{id} {status}: no content"));
            assert_eq!(content.len(), 1, "{id} {status}: exactly one media type");
            let (media, body) = content.iter().next().expect("one media type");
            let name = schema_name(&body["schema"])
                .unwrap_or_else(|| panic!("{id} {status}: the body is a named schema"));
            if status == "200" {
                let expected = if name == "Event" {
                    "text/event-stream"
                } else {
                    "application/json"
                };
                assert_eq!(media, expected, "{id}: media type of the 200 response");
            } else {
                assert_eq!(
                    (media.as_str(), name),
                    ("application/json", "ErrorBody"),
                    "{id} {status}: an error is an ErrorBody"
                );
            }
        }
        if let Some(body) = operation.get("requestBody") {
            assert_eq!(body["required"], true, "{id}: the request body is required");
            let schema =
                request_schema(operation).unwrap_or_else(|| panic!("{id}: no request schema"));
            assert!(
                schema_name(schema).is_some(),
                "{id}: the request body is a named schema"
            );
        }
    }
}

#[test]
fn spec_schemas_are_valid_documented_and_strict() {
    let spec = spec();
    for (name, schema) in schemas(&spec) {
        assert_valid_schema(schema, name);
        assert!(schema["description"].is_string(), "{name}: no description");
        // The checks below, and the ones on field names in `no_secrets`, read
        // the named schemas only, so nothing may hide in an inline object.
        let mut inline = Vec::new();
        inline_objects(schema, name, &mut inline);
        assert!(
            inline.is_empty(),
            "{name}: an object inside a schema must be a named schema of its own: {inline:?}"
        );
        let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
            assert_ne!(
                schema["type"], "object",
                "{name}: an object schema lists its properties"
            );
            continue;
        };
        assert_eq!(
            schema["type"], "object",
            "{name}: a schema with properties is an object"
        );
        assert_eq!(
            schema["additionalProperties"], false,
            "{name}: `additionalProperties: false` keeps a misspelt field from passing"
        );
        let required: BTreeSet<&str> = schema["required"]
            .as_array()
            .unwrap_or_else(|| panic!("{name}: no `required` list"))
            .iter()
            .map(|field| field.as_str().expect("a required entry is a string"))
            .collect();
        let declared: BTreeSet<&str> = properties.keys().map(String::as_str).collect();
        assert_eq!(
            required, declared,
            "{name}: every property is required; a value that does not exist is null"
        );
        for (field, property) in properties {
            assert!(
                property["description"].is_string(),
                "{name}.{field}: no description"
            );
        }
    }
}

/// The M1 contract must not rest on a sketch, and a sketch must say it is one.
#[test]
fn unstable_marker_is_consistent() {
    let spec = spec();
    let all = schemas(&spec);
    let mut stable = BTreeSet::new();
    let mut sketched = 0;
    for (id, operation) in operations(&spec) {
        if is_unstable(operation) {
            sketched += 1;
            continue;
        }
        for name in schema_closure(&spec, operation) {
            assert!(
                !is_unstable(&all[&name]),
                "{id} is stable but uses the unstable schema `{name}`"
            );
            stable.insert(name);
        }
    }
    assert!(!stable.is_empty(), "the M1 operations are stable");
    assert!(sketched > 0, "the M2 and M3 operations are sketched");
    for (name, schema) in all {
        if is_unstable(schema) {
            continue;
        }
        assert!(
            stable.contains(name),
            "`{name}` is reached by unstable operations only; mark it `x-unstable: true`"
        );
        assert!(
            rust_type(name).is_some(),
            "`{name}` is stable, so a Rust type must carry it"
        );
    }
}
