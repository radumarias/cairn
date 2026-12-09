//! R3 guard: no source file in the workspace reads an environment variable
//! whose name ends in `_API_KEY`, or names a credential file.
//!
//! Naming such a variable is allowed (tests feed fake ones to the environment
//! scrubbers); reading one from the environment is not. This file is the only
//! one exempt, because it has to spell the patterns out.

use std::path::{Path, PathBuf};

const EXTENSIONS: &[&str] = &["rs", "ts", "js", "mjs", "cjs", "svelte", "sh", "py"];
const SKIP_DIRS: &[&str] = &[
    "target",
    "node_modules",
    ".git",
    "fixtures",
    "dist",
    "build",
];

/// Text right before a variable name that means "read this variable".
const READ_OPENERS: &[&str] = &[
    "var(",
    "var_os(",
    "env!(",
    "option_env!(",
    "process.env.",
    "process.env[",
    "import.meta.env.",
    "env.get(",
    "environ[",
    "environ.get(",
    "getenv(",
    "printenv",
    "${",
    "$",
];

/// Credential files of agent CLIs and common tools.
const KEY_FILES: &[&str] = &[
    ".credentials.json",
    "oauth_creds.json",
    ".codex/auth.json",
    ".aws/credentials",
    "application_default_credentials.json",
    ".netrc",
    "id_rsa",
    "id_ed25519",
    ".pem\"",
    ".p12\"",
    ".key\"",
];

const SUFFIX: &str = "_API_KEY";

/// Problems in one file's text.
fn violations(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut key_consts = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let at = |what: String| format!("line {}: {what}: {}", n + 1, line.trim());
        for (start, name) in key_names(line) {
            let before = line[..start].trim_end();
            let before = before
                .strip_suffix(['"', '\''])
                .unwrap_or(before)
                .trim_end();
            if READ_OPENERS.iter().any(|o| before.ends_with(o)) {
                found.push(at(format!("reads {name}")));
            }
            // `const NAME: &str = "X_API_KEY";` or `let name = "X_API_KEY";`
            if let Some(lhs) = before.strip_suffix('=') {
                let lhs = lhs.split(':').next().unwrap_or(lhs);
                if let Some(ident) = lhs.split_whitespace().last() {
                    key_consts.push(ident.to_owned());
                }
            }
        }
        if line.contains(SUFFIX) && (line.contains("vars()") || line.contains("vars_os()")) {
            found.push(at("filters the environment for API keys".into()));
        }
        for file in KEY_FILES {
            if line.contains(file) {
                found.push(at(format!("names the credential file {file}")));
            }
        }
    }
    for ident in key_consts {
        for opener in ["var(", "var_os(", "getenv("] {
            if text.contains(&format!("{opener}{ident})")) {
                found.push(format!("reads an API key through {ident}"));
            }
        }
    }
    found
}

/// Every `NAME_API_KEY` in a line with a non-empty `NAME`, and where it starts.
fn key_names(line: &str) -> Vec<(usize, &str)> {
    let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut names = Vec::new();
    let mut from = 0;
    while let Some(i) = line[from..].find(SUFFIX) {
        let end = from + i + SUFFIX.len();
        let start = line[..from + i]
            .rfind(|c: char| !is_ident(c))
            .map_or(0, |p| p + 1);
        let tail_is_ident = line[end..].chars().next().is_some_and(is_ident);
        if start < from + i && !tail_is_ident {
            names.push((start, &line[start..end]));
        }
        from = end;
    }
    names
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if !SKIP_DIRS.contains(&name.as_ref()) {
                sources(&path, out);
            }
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| EXTENSIONS.contains(&e))
        {
            out.push(path);
        }
    }
}

#[test]
fn no_source_file_reads_an_api_key_or_a_key_file() {
    let root = workspace();
    let me = Path::new(file!()).file_name().unwrap();
    let mut files = Vec::new();
    for dir in ["crates", "ui/src", "ui/tests", "scripts", "tests"] {
        sources(&root.join(dir), &mut files);
    }
    assert!(
        files.iter().any(|f| f.ends_with("src/runner.rs")),
        "the scan must see this crate's sources"
    );
    let mut problems = Vec::new();
    for file in files {
        if file.file_name() == Some(me) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        for v in violations(&text) {
            problems.push(format!(
                "{}: {v}",
                file.strip_prefix(&root).unwrap().display()
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "R3 violations:\n{}",
        problems.join("\n")
    );
}

#[test]
fn the_guard_catches_reads() {
    for bad in [
        r#"let k = std::env::var("ANTHROPIC_API_KEY")?;"#,
        r#"std::env::var_os( "OPENAI_API_KEY" )"#,
        r#"const K: Option<&str> = option_env!("GEMINI_API_KEY");"#,
        "const k = process.env.ANTHROPIC_API_KEY;",
        r#"const k = process.env["OPENAI_API_KEY"];"#,
        "const k = import.meta.env.VITE_OPENAI_API_KEY;",
        r#"curl -H "x-api-key: $ANTHROPIC_API_KEY""#,
        r#"echo "${OPENAI_API_KEY:-}""#,
        r#"key = os.environ["ANTHROPIC_API_KEY"]"#,
        r#"key = os.getenv("ANTHROPIC_API_KEY")"#,
        "for (k, v) in std::env::vars() { if k.ends_with(\"_API_KEY\") {} }",
        "const NAME: &str = \"ANTHROPIC_API_KEY\";\nfn f() { std::env::var(NAME); }",
        r#"std::fs::read_to_string(home.join(".claude/.credentials.json"))"#,
        r#"let p = home.join(".ssh/id_rsa");"#,
        r#"File::open("server.pem")"#,
    ] {
        assert!(!violations(bad).is_empty(), "missed: {bad}");
    }
}

#[test]
fn the_guard_allows_naming_without_reading() {
    for ok in [
        r#"("ANTHROPIC_API_KEY", "secret"),"#,
        r#""OPENAI_API_KEY=abc","#,
        r#"assert!(s.set_setting("OPENAI_API_KEY_2", "x").is_err());"#,
        r#"assert!(!env.contains("_API_KEY"), "{env}");"#,
        "/// Bare mode needs `ANTHROPIC_API_KEY`, so Cairn never uses it.",
        r#"let key = format!("{}_API_KEY", "ANTHROPIC");"#,
    ] {
        assert!(
            violations(ok).is_empty(),
            "false alarm: {ok}: {:?}",
            violations(ok)
        );
    }
}
