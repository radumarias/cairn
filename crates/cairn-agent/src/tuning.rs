//! Which model and effort each agent is asked for, per kind of task.
//!
//! Without a setting Cairn passes no model and no effort, so the developer's
//! own agent configuration applies, except for [`Task::Explain`]: a short
//! explanation of a few cited sentences is what a reader waits for in the UI,
//! so it gets a fast default ([`explain_default`]). A setting always wins over
//! a default.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use crate::Effort;

/// What a call is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    /// A short explanation of a symbol, step, area or path, in the UI or as
    /// a lesson written by `cairn bake`.
    Explain,
    /// Everything else: answering a question, building the domain view.
    Other,
}

/// A model and an effort; `None` leaves each to the agent's configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Choice {
    /// Model name or alias.
    pub model: Option<String>,
    /// Effort.
    pub effort: Option<Effort>,
}

/// One agent's settings. Every field is optional.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentTuning {
    /// Model for [`Task::Other`].
    pub model: Option<String>,
    /// Effort for [`Task::Other`].
    pub effort: Option<Effort>,
    /// Model for [`Task::Explain`]; without it, [`explain_default`]'s, and
    /// without that [`AgentTuning::model`].
    pub explain_model: Option<String>,
    /// Effort for [`Task::Explain`]; without it, [`explain_default`]'s, and
    /// without that [`AgentTuning::effort`].
    pub explain_effort: Option<Effort>,
}

/// The settings of every agent, by provider id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tuning {
    agents: BTreeMap<String, AgentTuning>,
}

impl Tuning {
    /// No settings: every agent's own configuration, and the explain defaults.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the agent `provider`'s settings.
    pub fn with(mut self, provider: impl Into<String>, agent: AgentTuning) -> Self {
        self.agents.insert(provider.into(), agent);
        self
    }

    /// The model and effort to ask `provider` for when doing `task`.
    pub fn choice(&self, provider: &str, task: Task) -> Choice {
        let set = self.agents.get(provider).cloned().unwrap_or_default();
        match task {
            Task::Other => Choice {
                model: set.model,
                effort: set.effort,
            },
            Task::Explain => {
                let default = explain_default(provider);
                Choice {
                    model: set.explain_model.or(default.model).or(set.model),
                    effort: set.explain_effort.or(default.effort).or(set.effort),
                }
            }
        }
    }
}

/// The model and effort an explanation asks `provider` for when nothing is
/// set. Measured with `scripts/bench-narration.sh`.
///
/// - Claude Code: Haiku at low effort. A developer's default model may be the
///   largest one, which takes many times longer for the same few sentences.
/// - Codex and Gemini: low effort; their model names change too often to pin.
/// - Ollama: nothing, since it runs whatever local model is installed.
pub fn explain_default(provider: &str) -> Choice {
    match provider {
        crate::providers::claude_code::ID => Choice {
            model: Some("haiku".to_owned()),
            effort: Some(Effort::Low),
        },
        crate::providers::codex::ID | crate::providers::gemini::ID => Choice {
            model: None,
            effort: Some(Effort::Low),
        },
        _ => Choice::default(),
    }
}

/// An effort name that is none of `low`, `medium`, `high`, `xhigh`, `max`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownEffort(pub String);

impl fmt::Display for UnknownEffort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?} is not an effort: use low, medium, high, xhigh or max",
            self.0
        )
    }
}

impl std::error::Error for UnknownEffort {}

impl FromStr for Effort {
    type Err = UnknownEffort;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "low" => Effort::Low,
            "medium" => Effort::Medium,
            "high" => Effort::High,
            "xhigh" => Effort::XHigh,
            "max" => Effort::Max,
            _ => return Err(UnknownEffort(s.to_owned())),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_set_keeps_the_agents_own_choice_except_for_explanations() {
        let t = Tuning::new();
        assert_eq!(t.choice("claude-code", Task::Other), Choice::default());
        assert_eq!(
            t.choice("claude-code", Task::Explain),
            Choice {
                model: Some("haiku".into()),
                effort: Some(Effort::Low)
            }
        );
        assert_eq!(t.choice("codex", Task::Explain).model, None);
        assert_eq!(t.choice("codex", Task::Explain).effort, Some(Effort::Low));
        assert_eq!(t.choice("ollama", Task::Explain), Choice::default());
    }

    #[test]
    fn a_setting_beats_the_default_and_stays_with_its_agent_and_task() {
        let t = Tuning::new().with(
            "claude-code",
            AgentTuning {
                model: Some("sonnet".into()),
                explain_model: Some("opus".into()),
                ..AgentTuning::default()
            },
        );
        let explain = t.choice("claude-code", Task::Explain);
        assert_eq!(explain.model.as_deref(), Some("opus"));
        // The effort was not set, so the default's stays.
        assert_eq!(explain.effort, Some(Effort::Low));
        assert_eq!(
            t.choice("claude-code", Task::Other).model.as_deref(),
            Some("sonnet")
        );
        assert_eq!(t.choice("codex", Task::Other), Choice::default());
    }

    #[test]
    fn with_no_explain_default_an_explanation_uses_the_agents_model() {
        let t = Tuning::new().with(
            "ollama",
            AgentTuning {
                model: Some("llama3.2".into()),
                ..AgentTuning::default()
            },
        );
        assert_eq!(
            t.choice("ollama", Task::Explain).model.as_deref(),
            Some("llama3.2")
        );
    }

    #[test]
    fn efforts_parse_from_their_names_only() {
        for e in [
            Effort::Low,
            Effort::Medium,
            Effort::High,
            Effort::XHigh,
            Effort::Max,
        ] {
            assert_eq!(e.as_str().parse::<Effort>(), Ok(e));
        }
        assert!("Low".parse::<Effort>().is_err());
        assert!("".parse::<Effort>().is_err());
    }
}
