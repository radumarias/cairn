//! How much the reader already knows.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Who a narration is written for. Each level gets its own guidance in the
/// prompt and its own cache entry.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ReaderLevel {
    /// New to the codebase and to its language.
    Beginner,
    /// Fluent in the language, new to this codebase.
    #[default]
    Intermediate,
    /// Experienced: wants the purpose, the invariants and the surprises.
    Expert,
}

impl ReaderLevel {
    /// Every level, from least to most experienced.
    pub const ALL: [ReaderLevel; 3] = [
        ReaderLevel::Beginner,
        ReaderLevel::Intermediate,
        ReaderLevel::Expert,
    ];

    /// The level's name: `beginner`, `intermediate` or `expert`. Also its
    /// value in the cache key.
    pub fn as_str(self) -> &'static str {
        match self {
            ReaderLevel::Beginner => "beginner",
            ReaderLevel::Intermediate => "intermediate",
            ReaderLevel::Expert => "expert",
        }
    }

    /// The most sentences a narration at this level asks for.
    pub fn max_sentences(self) -> usize {
        match self {
            ReaderLevel::Beginner => 6,
            ReaderLevel::Intermediate => 5,
            ReaderLevel::Expert => 4,
        }
    }

    /// What the prompt tells the model about the reader.
    pub(crate) fn guidance(self) -> &'static str {
        match self {
            ReaderLevel::Beginner => {
                "The reader is new to this codebase and to its programming language. \
                 Say what the code is for before how it works, name language features in \
                 plain words when they matter, and avoid jargon."
            }
            ReaderLevel::Intermediate => {
                "The reader knows the programming language but is new to this codebase. \
                 Say what the code is for, how it fits with what calls it and what it \
                 calls, and what is worth noticing."
            }
            ReaderLevel::Expert => {
                "The reader is an experienced developer. Be terse: the purpose, the \
                 invariants, the error paths and anything surprising. Skip what the \
                 signature already says."
            }
        }
    }
}

impl fmt::Display for ReaderLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A reader level name that is not `beginner`, `intermediate` or `expert`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown reader level {0:?}: expected beginner, intermediate or expert")]
pub struct UnknownLevel(pub String);

impl FromStr for ReaderLevel {
    type Err = UnknownLevel;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        ReaderLevel::ALL
            .into_iter()
            .find(|l| l.as_str() == s)
            .ok_or_else(|| UnknownLevel(s.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for l in ReaderLevel::ALL {
            assert_eq!(l.as_str().parse::<ReaderLevel>(), Ok(l));
            assert_eq!(serde_json::to_value(l).unwrap(), l.as_str());
        }
        assert!("Expert".parse::<ReaderLevel>().is_err());
    }

    #[test]
    fn levels_differ_in_guidance_and_length() {
        let g: Vec<_> = ReaderLevel::ALL.iter().map(|l| l.guidance()).collect();
        assert!(g[0] != g[1] && g[1] != g[2] && g[0] != g[2]);
        assert!(ReaderLevel::Beginner.max_sentences() > ReaderLevel::Expert.max_sentences());
    }
}
