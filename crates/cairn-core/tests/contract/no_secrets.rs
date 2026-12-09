//! Requirements R2 and R3: no field for a key or for a hosted service.

use std::fs;
use std::path::{Path as FsPath, PathBuf};

use crate::support::*;

/// Words that would make a field a credential or the address of a service.
/// A field name is snake_case, and each of its words is checked.
const FORBIDDEN_WORDS: &[&str] = &[
    "key",
    "keys",
    "apikey",
    "secret",
    "secrets",
    "password",
    "passwd",
    "credential",
    "credentials",
    "token",
    "tokens",
    "auth",
    "bearer",
    "url",
    "urls",
    "uri",
    "endpoint",
    "host",
    "hostname",
    "domain",
];

fn assert_field_is_allowed(owner: &str, field: &str) {
    assert!(
        !field.is_empty()
            && field
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
        "{owner}.{field}: a field name is snake_case"
    );
    for word in field.split('_') {
        assert!(
            !FORBIDDEN_WORDS.contains(&word),
            "{owner}.{field}: no field may hold a credential or the address of a service (`{word}`)"
        );
    }
}

#[test]
fn no_schema_has_a_field_for_a_key_or_a_service_address() {
    let spec = spec();
    let mut checked = 0;
    for (name, schema) in schemas(&spec) {
        for field in schema["properties"]
            .as_object()
            .into_iter()
            .flat_map(|map| map.keys())
        {
            assert_field_is_allowed(name, field);
            checked += 1;
        }
    }
    assert!(checked > 0, "the spec has fields to check");
    for (id, operation) in operations(&spec) {
        for parameter in operation["parameters"].as_array().into_iter().flatten() {
            let name = deref(&spec, parameter)["name"]
                .as_str()
                .expect("a parameter has a name");
            assert_field_is_allowed(id, name);
        }
    }
    assert!(
        spec["components"].get("securitySchemes").is_none(),
        "the token is part of the server URL; there is no credential to declare"
    );
}

/// Every `.rs` file under a directory, at any depth.
fn rust_sources(dir: &FsPath, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("src is listable") {
        let path = entry.expect("src is listable").path();
        if path.is_dir() {
            rust_sources(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            out.push(path);
        }
    }
}

/// A line without a leading `pub`, `pub(crate)` or the like.
fn without_visibility(line: &str) -> &str {
    let Some(rest) = line.strip_prefix("pub") else {
        return line;
    };
    let rest = match rest.strip_prefix('(') {
        Some(scope) => scope.split_once(')').map_or(rest, |(_, after)| after),
        None => rest,
    };
    rest.strip_prefix(' ').unwrap_or(line)
}

#[test]
fn no_rust_type_has_a_field_for_a_key_or_a_service_address() {
    let src = FsPath::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut sources = Vec::new();
    rust_sources(&src, &mut sources);
    let mut checked = 0;
    for path in sources {
        let file = path
            .strip_prefix(&src)
            .expect("a source file is under src")
            .display()
            .to_string();
        let text = fs::read_to_string(&path).expect("a source file is readable");
        // A field is a line `pub name: Type,` or, in an enum variant, `name: Type,`.
        for line in text.lines().map(str::trim) {
            // `#[serde(rename = "name")]` puts another name on the wire.
            if let Some((_, renamed)) = line.split_once("rename = \"") {
                let renamed = renamed.split('"').next().unwrap_or_default();
                assert_field_is_allowed(&file, renamed);
            }
            let line = without_visibility(line);
            let Some((name, _)) = line.split_once(": ") else {
                continue;
            };
            let is_field = line.ends_with(',')
                && !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
            if is_field {
                assert_field_is_allowed(&file, name);
                checked += 1;
            }
        }
    }
    assert!(
        checked > 40,
        "the scan finds the fields of the contract types, found {checked}"
    );
}
