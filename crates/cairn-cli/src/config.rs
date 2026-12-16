//! `.cairn/config.toml`: optional settings with defaults.
//!
//! There are no key or secret fields. Unknown fields are refused, so a pasted
//! `api_key` is an error and not silently kept. An error names the field and
//! the line and never repeats a value from the file.
//!
//! `[agent] ollama_model = "llama3.2"` names the model Ollama is asked for; without it
//! the first installed chat model is used.
//!
//! `[agent] domain_timeout_secs = 900` is how long `cairn bake` waits for the
//! domain view (the default; see [`DEFAULT_DOMAIN_TIMEOUT`]).
//!
//! `[agent.<id>]` (`claude-code`, `codex`, `gemini`, `ollama`) names the model
//! and effort that agent is asked for. `model` and `effort` apply to Ask and
//! to the domain view; `explain_model` and `explain_effort` to explanations
//! and lessons, which otherwise use a fast default
//! ([`cairn_agent::tuning::explain_default`]):
//!
//! ```toml
//! [agent.claude-code]
//! model = "sonnet"          # unset: the model Claude Code is set to
//! effort = "medium"
//! explain_model = "sonnet"  # the default
//! explain_effort = "low"    # the default
//! ```
//!
//! `[system]` declares several repositories learned together; the directory
//! that holds `.cairn/` is then not a repository itself:
//!
//! ```toml
//! [system]
//! name = "notes"        # optional label
//!
//! [[system.repos]]
//! name = "core"         # part of every id: renaming it changes them
//! path = "notes-core"   # relative to the directory that holds .cairn/, or absolute
//!
//! [[system.repos]]
//! name = "cli"
//! path = "../elsewhere/notes-cli"
//! ```

use std::path::{Path, PathBuf};
use std::time::Duration;

use cairn_agent::runner::without_verbatim;
use cairn_agent::{AgentTuning, Choice, Effort, Tuning, providers};
use cairn_graph::engine::{Member, System, is_member_name, merge::MAX_NAME_LEN};
use serde::Deserialize;
use toml::Spanned;

/// Time `cairn bake` gives the agent to write the domain view by default.
/// The view is one large answer, written once and not waited on in the UI,
/// so it gets far longer than an explanation (the agent's 180 s); the
/// developer's default model at full effort can take several minutes.
pub const DEFAULT_DOMAIN_TIMEOUT: Duration = Duration::from_secs(900);

/// The longest time `cairn bake` gives the domain view, whatever
/// `domain_timeout_secs` says: a hundred years, so a larger value still means
/// no deadline in practice, while a deadline computed from it never overflows
/// the clock (the Ollama client panics on one that does).
const MAX_DOMAIN_TIMEOUT: Duration = Duration::from_secs(100 * 365 * 24 * 60 * 60);

/// Where the config file lives, relative to the repository root.
pub const CONFIG_PATH: &str = ".cairn/config.toml";

/// Why the config could not be loaded.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The file exists but could not be read.
    #[error("cannot read {path}")]
    Read {
        /// The file.
        path: String,
        /// The cause.
        source: std::io::Error,
    },
    /// The file is not valid for Cairn.
    #[error("invalid {path}: {message}")]
    Parse {
        /// The file.
        path: String,
        /// The cause.
        message: String,
    },
}

/// The settings of `.cairn/config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// `[serve]`.
    pub serve: ServeSection,
    /// `[graph]`.
    pub graph: GraphSection,
    /// `[agent]`.
    pub agent: AgentSection,
    /// `[system]`: present when this directory declares several repositories.
    pub system: Option<SystemSection>,
}

/// `[serve]`: how `cairn serve` starts.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServeSection {
    /// Port to listen on. `None` picks a free port.
    pub port: Option<u16>,
    /// Open the browser on start.
    pub open: bool,
}

impl Default for ServeSection {
    fn default() -> Self {
        Self {
            port: None,
            open: true,
        }
    }
}

/// `[graph]`: how graphify runs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GraphSection {
    /// Seconds one graphify run may take. `None` keeps the built-in limit.
    pub timeout_secs: Option<u64>,
}

/// `[agent]`: which model the agents are asked for, and how long `bake`
/// waits for the domain view.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AgentSection {
    /// The Ollama model to ask for. `None` uses the first one installed. Not
    /// sent to any other agent.
    pub ollama_model: Option<String>,
    /// Seconds `cairn bake` gives the agent to write the domain view. `None`
    /// keeps [`DEFAULT_DOMAIN_TIMEOUT`].
    pub domain_timeout_secs: Option<u64>,
    /// `[agent.claude-code]`.
    #[serde(rename = "claude-code")]
    pub claude_code: AgentEntry,
    /// `[agent.codex]`.
    pub codex: AgentEntry,
    /// `[agent.gemini]`.
    pub gemini: AgentEntry,
    /// `[agent.ollama]`. `model` here and `ollama_model` above are one
    /// setting; naming both is refused.
    pub ollama: AgentEntry,
}

/// `[agent.<id>]`: the model and effort one agent is asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AgentEntry {
    /// Model for Ask and the domain view.
    pub model: Option<String>,
    /// Effort for Ask and the domain view.
    pub effort: Option<String>,
    /// Model for explanations and lessons.
    pub explain_model: Option<String>,
    /// Effort for explanations and lessons.
    pub explain_effort: Option<String>,
}

impl AgentEntry {
    /// The settings of the agent `id`, or what is wrong with the first field
    /// that is not a model name or an effort; never the value itself.
    fn tuning(&self, id: &str) -> Result<AgentTuning, String> {
        let model = |field: &str, m: &Option<String>| match m {
            Some(m) if !providers::valid_model(id, m) => {
                Err(format!("agent.{id}.{field} is not a model name {id} takes"))
            }
            m => Ok(m.clone()),
        };
        let effort = |field: &str, e: &Option<String>| {
            e.as_deref()
                .map(str::parse::<Effort>)
                .transpose()
                .map_err(|err| format!("agent.{id}.{field}: {err}"))
        };
        Ok(AgentTuning {
            other: Choice {
                model: model("model", &self.model)?,
                effort: effort("effort", &self.effort)?,
            },
            explain: Choice {
                model: model("explain_model", &self.explain_model)?,
                effort: effort("explain_effort", &self.explain_effort)?,
            },
        })
    }
}

impl AgentSection {
    /// Each agent's id and section.
    fn entries(&self) -> [(&'static str, &AgentEntry); 4] {
        [
            (providers::claude_code::ID, &self.claude_code),
            (providers::codex::ID, &self.codex),
            (providers::gemini::ID, &self.gemini),
            (providers::ollama::ID, &self.ollama),
        ]
    }

    /// The settings of every agent, or what is wrong with them.
    fn checked(&self) -> Result<Tuning, String> {
        if self.ollama_model.is_some() && self.ollama.model.is_some() {
            return Err(
                "agent.ollama_model and agent.ollama.model name the same setting; keep one".into(),
            );
        }
        let mut tuning = Tuning::new();
        for (id, entry) in self.entries() {
            let mut agent = entry.tuning(id)?;
            if id == providers::ollama::ID {
                agent.other.model = agent.other.model.or_else(|| self.ollama_model.clone());
            }
            tuning = tuning.with(id, agent);
        }
        Ok(tuning)
    }

    /// The settings of every agent. A parsed [`Config`] has been checked; an
    /// unchecked section that fails gives the defaults.
    pub fn tuning(&self) -> Tuning {
        self.checked().unwrap_or_default()
    }
}

/// `[system]`: several repositories learned together.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SystemSection {
    /// A label for the whole; the directory's name when absent. Part of no id.
    #[serde(default)]
    pub name: Option<Spanned<String>>,
    /// `[[system.repos]]`: at least two.
    #[serde(default)]
    pub repos: Vec<RepoEntry>,
    /// The line of `name`, set by [`Config::parse`]; 0 when unknown.
    #[serde(skip)]
    name_line: usize,
}

/// One `[[system.repos]]` entry.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepoEntry {
    /// The declared name: the tag of its node ids and the first segment of
    /// its files. See [`is_member_name`].
    pub name: Spanned<String>,
    /// Its directory, relative to the directory that holds `.cairn/`, or absolute.
    pub path: Spanned<String>,
    /// The lines of `name` and `path`, set by [`Config::parse`]; 0 when unknown.
    #[serde(skip)]
    lines: (usize, usize),
}

/// The 1-based line of byte `offset` in `text`.
fn line_of(text: &str, offset: usize) -> usize {
    text[..offset.min(text.len())].matches('\n').count() + 1
}

/// `line N: <field> <what>`, or without the line when it is not known.
fn at(line: usize, field: String, what: &str) -> String {
    if line == 0 {
        format!("{field} {what}")
    } else {
        format!("line {line}: {field} {what}")
    }
}

impl SystemSection {
    /// The checks that need only the text.
    fn check(&self) -> Result<(), String> {
        if let Some(name) = &self.name
            && name.get_ref().trim().is_empty()
        {
            return Err(at(
                self.name_line,
                "system.name".into(),
                "must not be empty",
            ));
        }
        if self.repos.len() < 2 {
            return Err(format!(
                "system.repos lists {} repositories; at least two are needed",
                self.repos.len()
            ));
        }
        for (i, entry) in self.repos.iter().enumerate() {
            let (name_line, path_line) = entry.lines;
            let field = |f: &str| format!("system.repos[{i}].{f}");
            if !is_member_name(entry.name.get_ref()) {
                return Err(at(
                    name_line,
                    field("name"),
                    &format!(
                        "must be 1 to {MAX_NAME_LEN} characters of a-z, 0-9, '-', '_' and '.', \
                         start with a letter or a digit, not end with '.', and not be a \
                         device name Windows reserves (con, prn, aux, nul, com1 to com9, \
                         lpt1 to lpt9) before its first '.'"
                    ),
                ));
            }
            if let Some(j) = self.repos[..i]
                .iter()
                .position(|e| e.name.get_ref() == entry.name.get_ref())
            {
                let first = self.repos[j].lines.0;
                return Err(at(
                    name_line,
                    field("name"),
                    &format!("repeats system.repos[{j}].name (line {first})"),
                ));
            }
            if entry.path.get_ref().is_empty() {
                return Err(at(path_line, field("path"), "is empty"));
            }
        }
        Ok(())
    }
}

impl Config {
    /// Loads `<repo>/.cairn/config.toml`; a missing file gives the defaults.
    /// With `[system]`, each repository's path is checked too (see [`Config::system`]).
    pub fn load(repo: &Path) -> Result<Self, ConfigError> {
        let path = repo.join(CONFIG_PATH);
        let shown = path.display().to_string();
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let config = Self::parse(&text, &shown)?;
                config.system(repo)?;
                Ok(config)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(ConfigError::Read {
                path: shown,
                source,
            }),
        }
    }

    /// Parses config text; `path` is only used in the error. The paths of
    /// `[system]` are checked by [`Config::system`], which needs the directory.
    pub fn parse(text: &str, path: &str) -> Result<Self, ConfigError> {
        // Never echo the source text: a pasted key would reach the terminal.
        let mut config: Self = toml::from_str(text).map_err(|e| {
            let line = e
                .span()
                .map(|s| text[..s.start.min(text.len())].matches('\n').count() + 1);
            let message = without_strings(e.message());
            ConfigError::Parse {
                path: path.to_string(),
                message: match line {
                    Some(l) => format!("line {l}: {message}"),
                    None => message,
                },
            }
        })?;
        if config.agent.domain_timeout_secs == Some(0) {
            return Err(ConfigError::Parse {
                path: path.to_string(),
                message: "agent.domain_timeout_secs must be at least 1".into(),
            });
        }
        if config.graph.timeout_secs == Some(0) {
            return Err(ConfigError::Parse {
                path: path.to_string(),
                message: "graph.timeout_secs must be at least 1".into(),
            });
        }
        if config
            .agent
            .ollama_model
            .as_deref()
            .is_some_and(|m| m.trim().is_empty() || m.trim() != m)
        {
            return Err(ConfigError::Parse {
                path: path.to_string(),
                message: "agent.ollama_model must be a model name, with no spaces around it".into(),
            });
        }
        config
            .agent
            .checked()
            .map_err(|message| ConfigError::Parse {
                path: path.to_string(),
                message,
            })?;
        if let Some(system) = &mut config.system {
            if let Some(name) = &system.name {
                system.name_line = line_of(text, name.span().start);
            }
            for entry in &mut system.repos {
                entry.lines = (
                    line_of(text, entry.name.span().start),
                    line_of(text, entry.path.span().start),
                );
            }
            system.check().map_err(|message| ConfigError::Parse {
                path: path.to_string(),
                message,
            })?;
        }
        Ok(config)
    }

    /// The repositories `[system]` declares, with `dir` (the directory that
    /// holds `.cairn/`) as home; `None` without `[system]`.
    ///
    /// Refuses a path that is not a directory, two paths that resolve to one
    /// directory, a path inside another, and a path that is `dir` or
    /// contains it. Every path is canonical in the result.
    pub fn system(&self, dir: &Path) -> Result<Option<System>, ConfigError> {
        let Some(section) = &self.system else {
            return Ok(None);
        };
        let shown = dir.join(CONFIG_PATH).display().to_string();
        let fail = |message: String| ConfigError::Parse {
            path: shown.clone(),
            message,
        };
        let home = dir
            .canonicalize()
            .map_err(|e| fail(format!("cannot resolve its directory: {e}")))?;
        let mut roots: Vec<PathBuf> = Vec::with_capacity(section.repos.len());
        for (i, entry) in section.repos.iter().enumerate() {
            let line = entry.lines.1;
            let field = || format!("system.repos[{i}].path");
            let path = Path::new(entry.path.get_ref());
            let root = match home.join(path).canonicalize() {
                Ok(root) if root.is_dir() => root,
                Ok(_) => return Err(fail(at(line, field(), "is not a directory"))),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    return Err(fail(at(line, field(), "is not a directory")));
                }
                // The kind only: the io error's text could carry the path.
                Err(e) => {
                    let what = format!("cannot be resolved: {}", e.kind());
                    return Err(fail(at(line, field(), &what)));
                }
            };
            if home.starts_with(&root) {
                return Err(fail(at(
                    line,
                    field(),
                    "is the directory that holds .cairn/config.toml, or contains it",
                )));
            }
            let cairn = home.join(".cairn");
            let cairn = cairn.canonicalize().unwrap_or(cairn);
            if root.starts_with(&cairn) {
                return Err(fail(at(line, field(), "lies inside .cairn/")));
            }
            if cairn.starts_with(&root) {
                return Err(fail(at(line, field(), "contains .cairn/ through a link")));
            }
            for (j, other) in roots.iter().enumerate() {
                let relation = if *other == root {
                    "is the same directory as"
                } else if root.starts_with(other) {
                    "lies inside"
                } else if other.starts_with(&root) {
                    "contains"
                } else {
                    continue;
                };
                let other_line = section.repos[j].lines.1;
                return Err(fail(at(
                    line,
                    field(),
                    &format!("{relation} system.repos[{j}].path (line {other_line})"),
                )));
            }
            roots.push(root);
        }
        let members = section
            .repos
            .iter()
            .zip(roots)
            .map(|(entry, root)| Member {
                name: entry.name.get_ref().clone(),
                root: without_verbatim(root),
            })
            .collect();
        // Compared as canonical above; shown and handed to graphify without
        // the `\\?\` prefix Windows adds.
        let home = without_verbatim(home);
        Ok(Some(System { home, members }))
    }

    /// The time `cairn bake` gives the agent to write the domain view, at most
    /// a hundred years.
    pub fn domain_timeout(&self) -> Duration {
        self.agent
            .domain_timeout_secs
            .map_or(DEFAULT_DOMAIN_TIMEOUT, |s| {
                Duration::from_secs(s).min(MAX_DOMAIN_TIMEOUT)
            })
    }

    /// The graphify run limit.
    pub fn graph_timeout(&self) -> Duration {
        self.graph
            .timeout_secs
            .map_or(cairn_graph::engine::DEFAULT_TIMEOUT, Duration::from_secs)
    }
}

/// `message` without the text of any string value in it. serde names a
/// string of the wrong type as `string "<value>"`, such as a key pasted as
/// `[agent] claude-code = "..."`, so that value is left out.
fn without_strings(message: &str) -> String {
    const MARK: &str = "string \"";
    let mut out = String::with_capacity(message.len());
    let mut rest = message;
    while let Some(at) = rest.find(MARK) {
        out.push_str(&rest[..at]);
        out.push_str("a string");
        // The value is written as a Rust string literal: skip to its closing
        // quote, past any escaped one.
        let value = &rest[at + MARK.len()..];
        let mut escaped = false;
        let mut end = value.len();
        for (i, c) in value.char_indices() {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => {
                    end = i + 1;
                    break;
                }
                _ => {}
            }
        }
        rest = &value[end..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let c = Config::load(dir.path()).unwrap();
        assert_eq!(c, Config::default());
        assert!(c.serve.open);
        assert_eq!(c.serve.port, None);
    }

    #[test]
    fn reads_values() {
        let c = Config::parse(
            "[serve]\nport = 4000\nopen = false\n[graph]\ntimeout_secs = 9",
            "x",
        )
        .unwrap();
        assert_eq!(c.serve.port, Some(4000));
        assert!(!c.serve.open);
        assert_eq!(c.graph_timeout(), Duration::from_secs(9));
    }

    #[test]
    fn unknown_and_key_fields_are_refused() {
        assert!(Config::parse("api_key = \"x\"", "x").is_err());
        assert!(Config::parse("[serve]\napi_key = \"x\"", "x").is_err());
        let err = Config::parse("[serve]\nport = \"a\"", "p").unwrap_err();
        assert!(err.to_string().starts_with("invalid p"));
        assert!(Config::parse("[graph]\ntimeout_secs = 0", "x").is_err());
        assert!(Config::parse("[agent]\ndomain_timeout_secs = 0", "x").is_err());
        assert_eq!(Config::default().domain_timeout(), DEFAULT_DOMAIN_TIMEOUT);
        let c = Config::parse("[agent]\ndomain_timeout_secs = 1200", "x").unwrap();
        assert_eq!(c.domain_timeout(), Duration::from_secs(1200));
        // The largest value TOML holds is capped, so a deadline can be computed from it.
        let c = Config::parse("[agent]\ndomain_timeout_secs = 9223372036854775807", "x").unwrap();
        assert_eq!(c.domain_timeout(), MAX_DOMAIN_TIMEOUT);
        assert!(
            std::time::Instant::now()
                .checked_add(c.domain_timeout())
                .is_some()
        );
    }

    #[test]
    fn the_agent_section_names_the_ollama_model() {
        assert_eq!(Config::default().agent.ollama_model, None);
        let c = Config::parse("[agent]\nollama_model = \"llama3.2\"", "x").unwrap();
        assert_eq!(c.agent.ollama_model.as_deref(), Some("llama3.2"));
        assert!(Config::parse("[agent]\nollama_model = \" \"", "x").is_err());
        assert!(Config::parse("[agent]\nmodel = \"x\"", "x").is_err());
        assert!(Config::parse("[agent]\napi_key = \"x\"", "x").is_err());
    }

    #[test]
    fn each_agent_names_its_models_and_efforts() {
        use cairn_agent::{Choice, Task};
        let c = Config::parse(
            "[agent.claude-code]\nmodel = \"sonnet\"\neffort = \"medium\"\n\
             explain_model = \"opus\"\n[agent.codex]\nexplain_effort = \"high\"",
            "x",
        )
        .unwrap();
        let t = c.agent.tuning();
        assert_eq!(
            t.choice("claude-code", Task::Other),
            Choice {
                model: Some("sonnet".into()),
                effort: Some(Effort::Medium)
            }
        );
        assert_eq!(
            t.choice("claude-code", Task::Explain),
            Choice {
                model: Some("opus".into()),
                effort: Some(Effort::Low)
            }
        );
        assert_eq!(t.choice("codex", Task::Explain).effort, Some(Effort::High));
        // Nothing set: the explain default, and the agent's own otherwise.
        let t = Config::default().agent.tuning();
        assert_eq!(
            t.choice("claude-code", Task::Explain).model.as_deref(),
            Some("sonnet")
        );
        assert_eq!(t.choice("claude-code", Task::Other), Choice::default());
    }

    #[test]
    fn ollama_model_is_the_ollama_agents_model() {
        use cairn_agent::Task;
        let c = Config::parse("[agent]\nollama_model = \"llama3.2\"", "x").unwrap();
        let t = c.agent.tuning();
        for task in [Task::Other, Task::Explain] {
            assert_eq!(t.choice("ollama", task).model.as_deref(), Some("llama3.2"));
        }
        let both = "[agent]\nollama_model = \"a\"\n[agent.ollama]\nmodel = \"b\"";
        assert!(Config::parse(both, "x").is_err());
    }

    #[test]
    fn bad_models_and_efforts_are_refused_without_echoing_them() {
        for text in [
            "[agent.claude-code]\nmodel = \"--SECRET\"",
            "[agent.claude-code]\nexplain_model = \"a SECRET\"",
            "[agent.gemini]\neffort = \"SECRET\"",
            "[agent.ollama]\nexplain_effort = \"\"",
            "[agent.claude-code]\napi_key = \"SECRET\"",
            "[agent.cursor]\nmodel = \"x\"",
            // A string where a table belongs is named without its text.
            "[agent]\nclaude-code = \"sk-SECRET\"",
            "[agent]\ncodex = \"a\\\"SECRET\\\"\"",
            "agent = \"SECRET\"",
        ] {
            let err = Config::parse(text, "x").unwrap_err().to_string();
            assert!(!err.contains("SECRET"), "{err}");
        }
    }

    #[test]
    fn errors_never_echo_the_source_text() {
        let err = Config::parse("\napi_key = \"sk-SECRET\"", "x").unwrap_err();
        assert!(!err.to_string().contains("SECRET"), "{err}");
        assert!(err.to_string().contains("line 2"), "{err}");
    }

    /// A directory with `repos` subdirectories and the given config text.
    fn system_dir(dirs: &[&str], config: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for d in dirs {
            std::fs::create_dir_all(dir.path().join(d)).unwrap();
        }
        std::fs::create_dir_all(dir.path().join(".cairn")).unwrap();
        std::fs::write(dir.path().join(CONFIG_PATH), config).unwrap();
        dir
    }

    fn repos(entries: &[(&str, &str)]) -> String {
        entries
            .iter()
            .map(|(n, p)| format!("[[system.repos]]\nname = \"{n}\"\npath = \"{p}\"\n"))
            .collect()
    }

    /// The error of loading a system with these entries.
    fn load_err(dirs: &[&str], entries: &[(&str, &str)]) -> String {
        let dir = system_dir(dirs, &format!("[system]\n{}", repos(entries)));
        Config::load(dir.path()).unwrap_err().to_string()
    }

    #[test]
    fn reads_a_system_and_resolves_its_members() {
        let dir = system_dir(
            &["notes-core", "nested/notes-cli"],
            &format!(
                "[serve]\nopen = false\n[system]\nname = \"notes\"\n{}",
                repos(&[("core", "notes-core"), ("cli", "./nested/notes-cli/")])
            ),
        );
        let config = Config::load(dir.path()).unwrap();
        let section = config.system.as_ref().unwrap();
        assert_eq!(section.name.as_ref().unwrap().get_ref(), "notes");
        assert_eq!(section.repos[1].name.get_ref(), "cli");
        let system = config.system(dir.path()).unwrap().unwrap();
        let home = without_verbatim(dir.path().canonicalize().unwrap());
        assert_eq!(system.home, home);
        // Windows: no `\\?\` prefix on what is shown or handed to graphify.
        assert!(!system.home.to_string_lossy().starts_with(r"\\?\"));
        let members: Vec<_> = system
            .members
            .iter()
            .map(|m| (m.name.as_str(), m.root.clone()))
            .collect();
        assert_eq!(
            members,
            [
                ("core", home.join("notes-core")),
                ("cli", home.join("nested/notes-cli")),
            ]
        );
        assert!(!config.serve.open);
    }

    #[test]
    fn a_path_may_be_absolute_or_lead_out_of_the_directory() {
        let outside = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(home.join(".cairn")).unwrap();
        std::fs::create_dir(dir.path().join("sibling")).unwrap();
        // Forward slashes, so a Windows path is no escape in a TOML string.
        let outside_text = outside.path().to_str().unwrap().replace('\\', "/");
        let text = format!(
            "[system]\n{}",
            repos(&[("a", &outside_text), ("b", "../sibling"),])
        );
        std::fs::write(home.join(CONFIG_PATH), text).unwrap();
        let system = Config::load(&home).unwrap().system(&home).unwrap().unwrap();
        assert_eq!(
            system.members[0].root,
            without_verbatim(outside.path().canonicalize().unwrap())
        );
        assert_eq!(
            system.members[1].root,
            without_verbatim(dir.path().join("sibling").canonicalize().unwrap())
        );
    }

    #[test]
    fn no_system_table_is_one_repository() {
        let c = Config::parse("[serve]\nport = 1", "x").unwrap();
        assert_eq!(c.system, None);
        assert_eq!(c.system(Path::new("/nowhere")).unwrap(), None);
    }

    #[test]
    fn unknown_fields_in_a_system_are_refused() {
        let two = repos(&[("a", "a"), ("b", "b")]);
        for text in [
            format!("[system]\nlabel = \"x\"\n{two}"),
            format!("[system]\n{two}api_key = \"x\"\n"),
        ] {
            let err = Config::parse(&text, "p").unwrap_err().to_string();
            assert!(err.contains("unknown field"), "{err}");
        }
        let err = Config::parse("[system]\n[[system.repos]]\nname = \"a\"\n", "p")
            .unwrap_err()
            .to_string();
        assert!(err.contains("missing field `path`"), "{err}");
    }

    #[test]
    fn fewer_than_two_repositories_are_refused() {
        for text in [
            "[system]\n".to_string(),
            format!("[system]\n{}", repos(&[("a", "a")])),
        ] {
            let err = Config::parse(&text, "p").unwrap_err().to_string();
            assert!(err.contains("system.repos"), "{err}");
            assert!(err.contains("at least two"), "{err}");
        }
        let err = Config::parse(
            &format!(
                "[system]\nname = \" \"\n{}",
                repos(&[("a", "a"), ("b", "b")])
            ),
            "p",
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("line 2: system.name must not be empty"),
            "{err}"
        );
    }

    #[test]
    fn a_name_outside_the_rule_is_refused_without_echoing_it() {
        for bad in [
            "Core",
            "-x",
            "x.",
            "a/b",
            "con",
            "lpt3.d",
            "sk-SECRET VALUE",
            &"a".repeat(65),
        ] {
            let text = format!("[system]\n{}", repos(&[("ok", "a"), (bad, "b")]));
            let err = Config::parse(&text, "p").unwrap_err().to_string();
            assert!(
                err.contains("line 6: system.repos[1].name must be"),
                "{bad}: {err}"
            );
            // Short values such as `con` are words of the rule itself.
            if bad.len() > 5 {
                assert!(!err.contains(bad), "{bad}: {err}");
            }
        }
    }

    #[test]
    fn a_repeated_name_is_refused() {
        let text = format!(
            "[system]\n{}",
            repos(&[("core", "a"), ("cli", "b"), ("core", "c")])
        );
        let err = Config::parse(&text, "p").unwrap_err().to_string();
        assert!(
            err.contains("line 9: system.repos[2].name repeats system.repos[0].name (line 3)"),
            "{err}"
        );
    }

    #[test]
    fn a_path_that_is_not_a_directory_is_refused() {
        let err = load_err(&["a"], &[("a", "a"), ("b", "SECRET-missing")]);
        assert!(
            err.contains("line 7: system.repos[1].path is not a directory"),
            "{err}"
        );
        assert!(!err.contains("SECRET"), "{err}");
        let dir = system_dir(
            &["a"],
            &format!("[system]\n{}", repos(&[("a", "a"), ("b", "file")])),
        );
        std::fs::write(dir.path().join("file"), "").unwrap();
        let err = Config::load(dir.path()).unwrap_err().to_string();
        assert!(
            err.contains("system.repos[1].path is not a directory"),
            "{err}"
        );
        let err = Config::parse(
            &format!("[system]\n{}", repos(&[("a", "a"), ("b", "")])),
            "p",
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("line 7: system.repos[1].path is empty"),
            "{err}"
        );
        #[cfg(any(unix, windows))]
        {
            #[cfg(unix)]
            use std::os::unix::fs::symlink as symlink_dir;
            // Windows: creating a link needs Developer Mode or an administrator,
            // which CI runners have.
            #[cfg(windows)]
            use std::os::windows::fs::symlink_dir;
            let dir = system_dir(
                &["a"],
                &format!("[system]\n{}", repos(&[("a", "a"), ("b", "loop")])),
            );
            symlink_dir("loop", dir.path().join("loop")).unwrap();
            let err = Config::load(dir.path()).unwrap_err().to_string();
            assert!(
                err.contains("system.repos[1].path cannot be resolved: "),
                "{err}"
            );
        }
    }

    #[test]
    fn two_paths_to_one_directory_are_refused() {
        let err = load_err(&["a"], &[("a", "a"), ("b", "./a/../a/")]);
        assert!(
            err.contains("line 7: system.repos[1].path is the same directory as system.repos[0].path (line 4)"),
            "{err}"
        );
        #[cfg(any(unix, windows))]
        {
            #[cfg(unix)]
            use std::os::unix::fs::symlink as symlink_dir;
            // Windows: creating a link needs Developer Mode or an administrator,
            // which CI runners have.
            #[cfg(windows)]
            use std::os::windows::fs::symlink_dir;
            let dir = system_dir(
                &["a"],
                &format!("[system]\n{}", repos(&[("a", "a"), ("b", "link")])),
            );
            symlink_dir(dir.path().join("a"), dir.path().join("link")).unwrap();
            let err = Config::load(dir.path()).unwrap_err().to_string();
            assert!(err.contains("is the same directory as"), "{err}");
        }
    }

    #[test]
    fn a_path_inside_another_member_is_refused_either_way() {
        let err = load_err(&["a/b"], &[("a", "a"), ("b", "a/b")]);
        assert!(
            err.contains("system.repos[1].path lies inside system.repos[0].path"),
            "{err}"
        );
        let err = load_err(&["a/b"], &[("b", "a/b"), ("a", "a")]);
        assert!(
            err.contains("system.repos[1].path contains system.repos[0].path"),
            "{err}"
        );
    }

    #[test]
    fn a_path_inside_dot_cairn_is_refused() {
        let err = load_err(
            &["a", ".cairn/system/graphs/old"],
            &[("a", "a"), ("b", ".cairn/system/graphs/old")],
        );
        assert!(
            err.contains("system.repos[1].path lies inside .cairn/"),
            "{err}"
        );
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn a_path_inside_a_linked_dot_cairn_is_refused() {
        #[cfg(unix)]
        use std::os::unix::fs::symlink as symlink_dir;
        // Windows: creating a link needs Developer Mode or an administrator,
        // which CI runners have.
        #[cfg(windows)]
        use std::os::windows::fs::symlink_dir;
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("outer/real");
        std::fs::create_dir_all(real.join("system/graphs/old")).unwrap();
        std::fs::create_dir(dir.path().join("a")).unwrap();
        symlink_dir(&real, dir.path().join(".cairn")).unwrap();
        let text = format!(
            "[system]\n{}",
            repos(&[("a", "a"), ("b", "outer/real/system/graphs/old")])
        );
        std::fs::write(real.join("config.toml"), text).unwrap();
        let err = Config::load(dir.path()).unwrap_err().to_string();
        assert!(
            err.contains("system.repos[1].path lies inside .cairn/"),
            "{err}"
        );
        let text = format!("[system]\n{}", repos(&[("a", "a"), ("b", "outer")]));
        std::fs::write(real.join("config.toml"), text).unwrap();
        let err = Config::load(dir.path()).unwrap_err().to_string();
        assert!(
            err.contains("system.repos[1].path contains .cairn/ through a link"),
            "{err}"
        );
    }

    #[test]
    fn the_directory_itself_or_one_above_it_is_refused() {
        for path in [".", "..", "./"] {
            let err = load_err(&["a"], &[("a", "a"), ("b", path)]);
            assert!(
                err.contains("system.repos[1].path is the directory that holds .cairn/config.toml, or contains it"),
                "{path}: {err}"
            );
        }
    }
}
