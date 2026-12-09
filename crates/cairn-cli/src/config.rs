//! `.cairn/config.toml`: optional settings with defaults.
//!
//! There are no key or secret fields. Unknown fields are refused, so a pasted
//! `api_key` is an error and not silently kept.

use std::path::Path;
use std::time::Duration;

use serde::Deserialize;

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

impl Config {
    /// Loads `<repo>/.cairn/config.toml`; a missing file gives the defaults.
    pub fn load(repo: &Path) -> Result<Self, ConfigError> {
        let path = repo.join(CONFIG_PATH);
        let shown = path.display().to_string();
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text, &shown),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(ConfigError::Read {
                path: shown,
                source,
            }),
        }
    }

    /// Parses config text; `path` is only used in the error.
    pub fn parse(text: &str, path: &str) -> Result<Self, ConfigError> {
        // Never echo the source text: a pasted key would reach the terminal.
        let config: Self = toml::from_str(text).map_err(|e| {
            let line = e
                .span()
                .map(|s| text[..s.start.min(text.len())].matches('\n').count() + 1);
            ConfigError::Parse {
                path: path.to_string(),
                message: match line {
                    Some(l) => format!("line {l}: {}", e.message()),
                    None => e.message().to_string(),
                },
            }
        })?;
        if config.graph.timeout_secs == Some(0) {
            return Err(ConfigError::Parse {
                path: path.to_string(),
                message: "graph.timeout_secs must be at least 1".into(),
            });
        }
        Ok(config)
    }

    /// The graphify run limit.
    pub fn graph_timeout(&self) -> Duration {
        self.graph
            .timeout_secs
            .map_or(cairn_graph::engine::DEFAULT_TIMEOUT, Duration::from_secs)
    }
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
    }

    #[test]
    fn errors_never_echo_the_source_text() {
        let err = Config::parse("\napi_key = \"sk-SECRET\"", "x").unwrap_err();
        assert!(!err.to_string().contains("SECRET"), "{err}");
        assert!(err.to_string().contains("line 2"), "{err}");
    }
}
