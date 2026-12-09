//! What a file is for, worked out from its path alone.
//!
//! graphify does not classify files, so enrichment does: [`classify`] maps a
//! repository path to a [`NodeCategory`] by rule, with no file read. The rules
//! are tried in this order: infrastructure by name or folder, then
//! documentation, data and configuration by name or extension, then tests by
//! name or folder (source files only), and anything else is code.

use cairn_core::NodeCategory;

/// The category of the file at `path`, a `/`-separated path relative to the
/// repository root. Case is ignored.
pub fn classify(path: &str) -> NodeCategory {
    let lower = path.replace('\\', "/").to_ascii_lowercase();
    let segs: Vec<&str> = lower.split('/').filter(|s| !s.is_empty()).collect();
    let Some((name, dirs)) = segs.split_last() else {
        return NodeCategory::Code;
    };
    let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    let stem = name.rsplit_once('.').map_or(*name, |(s, _)| s);

    if is_infra(name, stem, ext, dirs) {
        return NodeCategory::Infra;
    }
    if matches!(ext, "md" | "mdx" | "markdown" | "rst" | "adoc" | "txt")
        || matches!(
            stem,
            "license" | "licence" | "copying" | "notice" | "authors" | "changelog" | "readme"
        ) && ext.is_empty()
    {
        return NodeCategory::Docs;
    }
    if matches!(
        ext,
        "sql"
            | "csv"
            | "tsv"
            | "parquet"
            | "db"
            | "sqlite"
            | "sqlite3"
            | "ndjson"
            | "jsonl"
            | "avro"
            | "proto"
            | "graphql"
            | "gql"
    ) {
        return NodeCategory::Data;
    }
    if is_config(name, ext) {
        return NodeCategory::Config;
    }
    if is_test(name, stem, dirs) {
        return NodeCategory::Test;
    }
    NodeCategory::Code
}

fn is_infra(name: &str, stem: &str, ext: &str, dirs: &[&str]) -> bool {
    let in_dir = |d: &[&str]| dirs.iter().any(|s| d.contains(s));
    if dirs.windows(2).any(|w| w == [".github", "workflows"])
        || in_dir(&[
            ".circleci",
            ".buildkite",
            ".azure-pipelines",
            "terraform",
            "k8s",
            "helm",
        ])
    {
        return true;
    }
    stem == "dockerfile"
        || name.starts_with("dockerfile.")
        || name.ends_with(".dockerfile")
        || matches!(
            name,
            ".dockerignore"
                | "docker-compose.yml"
                | "docker-compose.yaml"
                | "compose.yml"
                | "compose.yaml"
                | ".gitlab-ci.yml"
                | "jenkinsfile"
                | "azure-pipelines.yml"
                | "bitbucket-pipelines.yml"
                | "vagrantfile"
                | "procfile"
                | "skaffold.yaml"
        )
        || matches!(ext, "tf" | "tfvars" | "hcl" | "bicep" | "nomad")
}

fn is_config(name: &str, ext: &str) -> bool {
    matches!(
        ext,
        "toml"
            | "yaml"
            | "yml"
            | "json"
            | "jsonc"
            | "json5"
            | "ini"
            | "cfg"
            | "conf"
            | "env"
            | "properties"
            | "lock"
            | "editorconfig"
            | "gitignore"
            | "gitattributes"
            | "npmrc"
            | "xml"
            | "plist"
    ) || matches!(
        name,
        "package-lock.json"
            | "yarn.lock"
            | "pnpm-lock.yaml"
            | "go.sum"
            | "go.mod"
            | "makefile"
            | "justfile"
            | "gemfile"
            | "rustfmt.toml"
            | ".gitignore"
            | ".gitattributes"
            | ".editorconfig"
            | ".npmrc"
            | ".prettierrc"
            | ".eslintrc"
            | ".env"
            | "cargo.lock"
    ) || name.starts_with(".env.")
        || (name.contains("config") && matches!(ext, "js" | "ts" | "mjs" | "cjs"))
}

fn is_test(name: &str, stem: &str, dirs: &[&str]) -> bool {
    dirs.iter().any(|d| {
        matches!(
            *d,
            "test" | "tests" | "__tests__" | "spec" | "specs" | "e2e" | "testdata"
        )
    }) || stem.starts_with("test_")
        || stem.ends_with("_test")
        || stem.ends_with(".test")
        || stem.ends_with(".spec")
        || stem.ends_with("_spec")
        || stem.ends_with("tests")
        || (stem.ends_with("test")
            && stem.chars().next().is_some_and(char::is_alphabetic)
            && name.ends_with(".java"))
        || name == "conftest.py"
}

#[cfg(test)]
mod tests {
    use super::*;
    use NodeCategory::*;

    #[test]
    fn classifies_by_path_and_extension() {
        let table = [
            ("src/main.rs", Code),
            ("app/models.py", Code),
            ("web/src/index.ts", Code),
            ("web/src/app.js", Code),
            ("web/src/App.svelte", Code),
            ("cmd/server/main.go", Code),
            ("src/main/java/com/acme/App.java", Code),
            ("src/Program.cs", Code),
            ("scripts/build.sh", Code),
            ("README.md", Docs),
            ("docs/guide.md", Docs),
            ("LICENSE", Docs),
            (".github/workflows/ci.yml", Infra),
            ("Dockerfile", Infra),
            ("services/api/Dockerfile.dev", Infra),
            ("docker-compose.yml", Infra),
            ("infra/main.tf", Infra),
            ("db/schema.sql", Data),
            ("data/users.csv", Data),
            ("Cargo.toml", Config),
            ("Cargo.lock", Config),
            ("package-lock.json", Config),
            ("yarn.lock", Config),
            ("poetry.lock", Config),
            ("config/app.yaml", Config),
            ("tsconfig.json", Config),
            (".gitignore", Config),
            ("tests/api.rs", Test),
            ("tests/fixtures/data.json", Config),
            ("pkg/store_test.go", Test),
            ("tests/test_items.py", Test),
            ("src/app.test.ts", Test),
            ("src/Foo.spec.ts", Test),
            ("src/test/java/FooTest.java", Test),
            ("Tests/FooTests.cs", Test),
            ("SRC/MAIN.RS", Code),
            ("", Code),
        ];
        for (path, want) in table {
            assert_eq!(classify(path), want, "{path}");
        }
    }
}
