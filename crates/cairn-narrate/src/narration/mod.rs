//! Narration: short explanations of code in which every sentence cites a file
//! and line the model was shown.
//!
//! 1. A [`SlotInput`] holds the graph facts and source slices for one slot;
//!    [`SlotInput::node`], [`SlotInput::step`], [`SlotInput::area`] and
//!    [`SlotInput::path_intro`] build one from the loaded graph.
//! 2. [`prompt`] turns it into a system prompt, a user prompt and an answer
//!    schema, at one of three [`ReaderLevel`]s.
//! 3. [`cite::validate`] keeps only the sentences whose every citation is
//!    inside the slices, and discards a narration with none left.
//! 4. [`Narrator`] ties these to a [`Provider`] and a [`NarrationCache`]:
//!    [`Narrator::lookup`] reads the cache only, [`Narrator::narrate`] asks
//!    the provider on a miss, once per key however many callers wait. With
//!    no provider, a failed call or no cited sentence, the caller gets the
//!    slot's [`Fallback`] (doc comment and signature), never an error (R4).
//!
//! Sentences are plain text. A client must never render them as HTML.

pub mod cache;
pub mod cite;
pub mod input;
mod level;
pub mod prompt;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cairn_agent::{DEFAULT_TIMEOUT, Effort, Provider, Request};
use cairn_core::Narration;
use tokio::sync::OnceCell;

pub use cache::{CacheError, CacheKey, DEFAULT_MODEL, MemoryCache, NarrationCache};
pub use cite::{DropReason, Dropped, Validated, validate};
pub use input::{Context, EnrichedNodes, Fallback, RepoFiles, SlotInput, SourceSlice, SourceText};
pub use level::{ReaderLevel, UnknownLevel};
pub use prompt::PROMPT_VERSION;

/// How a [`Narrator`] asks for narrations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NarratorOptions {
    /// Language tag of the narrations, such as `en`. Part of the cache key.
    pub language: String,
    /// Model to ask for. `None` keeps the developer's configured model and
    /// is keyed as [`DEFAULT_MODEL`].
    pub model: Option<String>,
    /// Effort to ask for. `None` keeps the developer's configured effort.
    pub effort: Option<Effort>,
    /// Time one provider call may take.
    pub timeout: Duration,
    /// The analysed repository, so the agent never runs inside it.
    pub repo: Option<PathBuf>,
}

impl Default for NarratorOptions {
    fn default() -> Self {
        NarratorOptions {
            language: "en".to_owned(),
            model: None,
            effort: None,
            timeout: DEFAULT_TIMEOUT,
            repo: None,
        }
    }
}

/// What the cache holds for a slot. Never starts an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    /// A narration of the code as it is now.
    Fresh(Narration),
    /// A narration of an earlier version of the code: the source changed, or
    /// moved, after it was written.
    Stale(Narration),
    /// Nothing cached, or no provider to key the cache by.
    Missing,
}

impl Lookup {
    /// The narration, fresh or stale.
    pub fn narration(&self) -> Option<&Narration> {
        match self {
            Lookup::Fresh(n) | Lookup::Stale(n) => Some(n),
            Lookup::Missing => None,
        }
    }

    /// Whether the narration describes code that has changed since.
    pub fn is_stale(&self) -> bool {
        matches!(self, Lookup::Stale(_))
    }
}

/// Where a narration came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Read from the cache: no provider was called.
    Cache,
    /// Written by the provider just now, and cached.
    Agent,
}

/// Why a slot shows its fallback instead of a narration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FallbackReason {
    /// No provider is configured or ready.
    NoProvider,
    /// The slot has no source to cite, so no sentence could be kept.
    NoSource,
    /// The provider call failed; the provider's own words.
    AgentFailed {
        /// Provider id.
        provider: String,
        /// What went wrong.
        message: String,
    },
    /// The provider answered, but no sentence had valid citations.
    NoCitedSentence {
        /// Provider id.
        provider: String,
    },
}

/// What fills a slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    /// A narration whose every sentence cites the code it was given.
    Narration {
        /// The narration.
        narration: Narration,
        /// Where it came from.
        origin: Origin,
    },
    /// The slot's doc comment and signature, and why there is no narration.
    Fallback {
        /// What to show.
        fallback: Fallback,
        /// Why.
        reason: FallbackReason,
    },
}

impl Content {
    /// The narration, if there is one.
    pub fn narration(&self) -> Option<&Narration> {
        match self {
            Content::Narration { narration, .. } => Some(narration),
            Content::Fallback { .. } => None,
        }
    }
}

type Flight = Arc<OnceCell<Content>>;

#[derive(Debug)]
struct Inner {
    provider: Option<Arc<dyn Provider>>,
    cache: Arc<dyn NarrationCache>,
    options: NarratorOptions,
    in_flight: Mutex<HashMap<CacheKey, Flight>>,
}

/// Writes narrations through a local agent, validates their citations and
/// caches them. Cheap to clone; clones share the cache and the calls in
/// flight.
#[derive(Debug, Clone)]
pub struct Narrator {
    inner: Arc<Inner>,
}

impl Narrator {
    /// A narrator that asks `provider` (or, with `None`, only ever falls
    /// back) and keeps narrations in `cache`.
    pub fn new(provider: Option<Arc<dyn Provider>>, cache: Arc<dyn NarrationCache>) -> Self {
        Self::with_options(provider, cache, NarratorOptions::default())
    }

    /// As [`Narrator::new`], with `options`.
    pub fn with_options(
        provider: Option<Arc<dyn Provider>>,
        cache: Arc<dyn NarrationCache>,
        options: NarratorOptions,
    ) -> Self {
        Narrator {
            inner: Arc::new(Inner {
                provider,
                cache,
                options,
                in_flight: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// The provider, if there is one.
    pub fn provider(&self) -> Option<&Arc<dyn Provider>> {
        self.inner.provider.as_ref()
    }

    /// The cache key for `input` at `level`, or `None` without a provider.
    pub fn key(&self, input: &SlotInput, level: ReaderLevel) -> Option<CacheKey> {
        let provider = self.inner.provider.as_ref()?;
        let o = &self.inner.options;
        Some(CacheKey {
            slot: input.slot.clone(),
            content_hash: input.content_hash(),
            prompt_version: PROMPT_VERSION.to_owned(),
            provider: provider.id().to_owned(),
            model: o.model.clone().unwrap_or_else(|| DEFAULT_MODEL.to_owned()),
            level,
            language: prompt::language_tag(&o.language).to_owned(),
        })
    }

    /// What the cache holds for `input` at `level`: fresh, stale, or
    /// nothing. Never calls the provider.
    pub fn lookup(&self, input: &SlotInput, level: ReaderLevel) -> Lookup {
        let Some(key) = self.key(input, level) else {
            return Lookup::Missing;
        };
        let cache = &self.inner.cache;
        if let Ok(Some(n)) = cache.get(&key) {
            return Lookup::Fresh(n);
        }
        match cache.latest_hash(&key) {
            Ok(Some(hash)) if hash != key.content_hash => match cache.get(&key.with_hash(hash)) {
                Ok(Some(n)) => Lookup::Stale(n),
                _ => Lookup::Missing,
            },
            _ => Lookup::Missing,
        }
    }

    /// The narration for `input` at `level`: from the cache, or written by
    /// the provider, validated and cached. Concurrent calls with the same key
    /// share one provider call. Never fails: without a narration the slot's
    /// fallback comes back with the reason.
    pub async fn narrate(&self, input: &SlotInput, level: ReaderLevel) -> Content {
        let fallback = |reason| Content::Fallback {
            fallback: input.fallback.clone(),
            reason,
        };
        let (Some(provider), Some(key)) = (self.inner.provider.clone(), self.key(input, level))
        else {
            return fallback(FallbackReason::NoProvider);
        };
        if input.sources.is_empty() {
            return fallback(FallbackReason::NoSource);
        }
        if let Ok(Some(narration)) = self.inner.cache.get(&key) {
            return Content::Narration {
                narration,
                origin: Origin::Cache,
            };
        }
        let flight = self.join(&key);
        let content = flight
            .cell
            .get_or_init(|| self.generate(provider.as_ref(), input, level, &key))
            .await
            .clone();
        drop(flight);
        content
    }

    /// The flight for `key`, joined or started.
    fn join(&self, key: &CacheKey) -> FlightGuard<'_> {
        let mut map = self
            .inner
            .in_flight
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let cell = map.entry(key.clone()).or_default().clone();
        FlightGuard {
            narrator: self,
            key: key.clone(),
            cell,
        }
    }

    async fn generate(
        &self,
        provider: &dyn Provider,
        input: &SlotInput,
        level: ReaderLevel,
        key: &CacheKey,
    ) -> Content {
        // A flight that ended between our cache read and joining has cached
        // its answer.
        if let Ok(Some(narration)) = self.inner.cache.get(key) {
            return Content::Narration {
                narration,
                origin: Origin::Cache,
            };
        }
        let fallback = |reason| Content::Fallback {
            fallback: input.fallback.clone(),
            reason,
        };
        let o = &self.inner.options;
        let mut req = Request::new(prompt::user_prompt(input), prompt::schema())
            .system(prompt::system_prompt(input.slot.kind, level, &o.language))
            .timeout(o.timeout);
        if let Some(m) = &o.model {
            req = req.model(m.clone());
        }
        if let Some(e) = o.effort {
            req = req.effort(e);
        }
        if let Some(r) = &o.repo {
            req = req.repo(r.clone());
        }
        let output = match provider.complete(req).await {
            Ok(r) => r.output,
            Err(e) => {
                return fallback(FallbackReason::AgentFailed {
                    provider: e.provider().to_owned(),
                    message: e.to_string(),
                });
            }
        };
        match validate(&output, &input.sources).narration {
            Some(narration) => {
                // A failed write only means the next call asks again.
                let _ = self.inner.cache.put(key, &narration);
                Content::Narration {
                    narration,
                    origin: Origin::Agent,
                }
            }
            None => fallback(FallbackReason::NoCitedSentence {
                provider: provider.id().to_owned(),
            }),
        }
    }
}

/// One caller's share of a flight. When the last caller leaves, or the
/// answer is in, the flight is removed so a later call reads the cache or
/// starts afresh.
struct FlightGuard<'a> {
    narrator: &'a Narrator,
    key: CacheKey,
    cell: Flight,
}

impl Drop for FlightGuard<'_> {
    fn drop(&mut self) {
        let mut map = self
            .narrator
            .inner
            .in_flight
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let ours = map
            .get(&self.key)
            .is_some_and(|c| Arc::ptr_eq(c, &self.cell));
        // The map holds one reference and this guard another; more means
        // other callers still wait on an unfinished flight.
        if ours && (self.cell.initialized() || Arc::strong_count(&self.cell) <= 2) {
            map.remove(&self.key);
        }
    }
}

#[cfg(test)]
mod tests;
