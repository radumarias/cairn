//! What a file is for, worked out from its path alone.
//!
//! graphify does not classify files, so enrichment does: [`classify`] maps a
//! repository path to a [`NodeCategory`] by rule, with no file read. The rules
//! are tried in this order: infrastructure by name or folder, then
//! documentation, data and configuration by name or extension, then tests by
//! name or folder, and anything else is code.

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
    let orig_name = path.rsplit(['/', '\\']).next().unwrap_or("");

    if is_infra(name, ext, dirs) {
        return NodeCategory::Infra;
    }
    if matches!(ext, "md" | "mdx" | "markdown" | "rst" | "adoc")
        || matches!(*name, "robots.txt" | "license.txt" | "licence.txt")
        || (ext.is_empty() || ext == "txt") && is_docs_stem(stem)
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
    if is_test(name, stem, orig_name, dirs) {
        return NodeCategory::Test;
    }
    NodeCategory::Code
}

/// Extensionless notice files and their usual variants (`LICENSE-MIT`).
fn is_docs_stem(stem: &str) -> bool {
    ["license", "licence", "copying", "notice"]
        .iter()
        .any(|p| stem.starts_with(p))
        || matches!(
            stem,
            "authors"
                | "changelog"
                | "readme"
                | "contributing"
                | "code_of_conduct"
                | "security"
                | "codeowners"
        )
}

fn is_infra(name: &str, ext: &str, dirs: &[&str]) -> bool {
    let in_dir = |d: &[&str]| dirs.iter().any(|s| d.contains(s));
    // Source code in a folder with an infra name (`internal/k8s/client.go`) stays code.
    let manifest = matches!(
        ext,
        "yaml" | "yml" | "json" | "tf" | "tfvars" | "hcl" | "tpl" | "toml"
    );
    if dirs.windows(2).any(|w| w == [".github", "workflows"])
        || manifest
            && in_dir(&[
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
    name == "dockerfile"
        || (name.starts_with("dockerfile.")
            && !matches!(
                ext,
                "rs" | "py" | "ts" | "js" | "go" | "java" | "cs" | "svelte" | "md"
            ))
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
        || name.starts_with("requirements") && ext == "txt"
        || name == "cmakelists.txt"
        || (name.contains(".config.") && matches!(ext, "js" | "ts" | "mjs" | "cjs"))
}

fn is_test(name: &str, stem: &str, orig_name: &str, dirs: &[&str]) -> bool {
    // `FooTest.cs`, `UserTests.php`, `FooSpec.scala`: a capitalised suffix after a lowercase letter.
    let pascal = orig_name
        .rsplit_once('.')
        .filter(|(_, e)| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "java" | "cs" | "kt" | "php" | "scala" | "swift"
            )
        })
        .is_some_and(|(s, _)| {
            ["Tests", "Test", "Spec"].iter().any(|suf| {
                s.strip_suffix(suf)
                    .and_then(|r| r.chars().last())
                    .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            })
        });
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
        || stem.ends_with("_tests")
        || stem == "tests"
        || pascal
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
            ("src/FooTest.cs", Test),
            ("src/UserTests.php", Test),
            ("src/Latest.java", Code),
            ("src/contests.rs", Code),
            ("internal/k8s/client.go", Code),
            ("terraform/README.md", Docs),
            ("k8s/deploy.yaml", Infra),
            ("src/configureStore.ts", Code),
            ("jest.config.js", Config),
            ("src/dockerfile.rs", Code),
            ("requirements.txt", Config),
            ("CMakeLists.txt", Config),
            ("LICENSE-MIT", Docs),
            ("README.txt", Docs),
            ("CONTRIBUTING", Docs),
            ("SRC/MAIN.RS", Code),
            ("", Code),
        ];
        for (path, want) in table {
            assert_eq!(classify(path), want, "{path}");
        }
    }
}
