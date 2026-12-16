//! Which model and effort each agent is asked for, per kind of task.
//!
//! Without a setting Cairn passes no model and no effort, so the developer's
//! own agent configuration applies, except for [`Task::Explain`]: a short
//! explanation of a few cited sentences is what a reader waits for in the UI,
//! so it gets a fast default ([`explain_default`]). A setting always wins over
//! a default.

use std::collections::BTreeMap;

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

/// One agent's settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentTuning {
    /// For [`Task::Other`].
    pub other: Choice,
    /// For [`Task::Explain`]. A field left unset takes [`explain_default`]'s,
    /// and without that [`AgentTuning::other`]'s.
    pub explain: Choice,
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
        let set = self.agents.get(provider);
        let other = set.map(|s| &s.other);
        match task {
            Task::Other => other.cloned().unwrap_or_default(),
            Task::Explain => {
                let default = explain_default(provider);
                let explain = set.map(|s| &s.explain);
                Choice {
                    model: explain
                        .and_then(|c| c.model.clone())
                        .or(default.model)
                        .or_else(|| other.and_then(|c| c.model.clone())),
                    effort: explain
                        .and_then(|c| c.effort)
                        .or(default.effort)
                        .or_else(|| other.and_then(|c| c.effort)),
                }
            }
        }
    }
}

/// The model and effort an explanation asks `provider` for when nothing is
/// set. Measured with `scripts/bench-narration.sh`.
///
/// - Claude Code: Sonnet at low effort. Measured on 2026-12-16 (three symbols,
///   Claude Code 2.1.341): Fable at default effort took 28-37 s an explanation,
///   Fable at low effort 6-11 s, Haiku at low effort 6-9 s (it took more turns
///   and wrote more), Sonnet at low effort 4.7-5.9 s, and kept every sentence.
/// - Codex and Gemini: low effort; their model names change too often to pin.
/// - Ollama: nothing, since it runs whatever local model is installed.
pub fn explain_default(provider: &str) -> Choice {
    match provider {
        crate::providers::claude_code::ID => Choice {
            model: Some("sonnet".to_owned()),
            effort: Some(Effort::Low),
        },
        crate::providers::codex::ID | crate::providers::gemini::ID => Choice {
            model: None,
            effort: Some(Effort::Low),
        },
        _ => Choice::default(),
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
                model: Some("sonnet".into()),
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
                other: Choice {
                    model: Some("sonnet".into()),
                    effort: None,
                },
                explain: Choice {
                    model: Some("opus".into()),
                    effort: None,
                },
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
                other: Choice {
                    model: Some("llama3.2".into()),
                    effort: None,
                },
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
        for e in Effort::ALL {
            assert_eq!(e.as_str().parse::<Effort>(), Ok(e));
        }
        assert!("Low".parse::<Effort>().is_err());
        assert!("".parse::<Effort>().is_err());
    }
}
