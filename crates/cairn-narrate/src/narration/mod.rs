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

// Kani proofs, built only by `cargo kani`, which sets `cfg(kani)`; the
// wrapper lets clippy accept that name without a change to Cargo.toml.
#[allow(unexpected_cfgs)]
#[path = "."]
mod kani_proofs {
    #[cfg(kani)]
    mod proofs;
}

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cairn_agent::{DEFAULT_TIMEOUT, Effort, Provider, Request};
use cairn_core::Narration;
use tokio::sync::OnceCell;

pub use cache::{
    CacheError, CacheKey, DEFAULT_MODEL, LATEST_HASH_MARKER, MemoryCache, NarrationCache,
};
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
    /// The analysed repositories (one, or every member of a system and the
    /// system's own directory), so the agent runs inside none of them.
    pub repos: Vec<PathBuf>,
    /// The provider id to read the cache under when no provider is ready,
    /// such as the one chosen in settings, so narrations written earlier
    /// still show while the agent is signed out or at its limit.
    pub cache_provider: Option<String>,
}

impl Default for NarratorOptions {
    fn default() -> Self {
        NarratorOptions {
            language: "en".to_owned(),
            model: None,
            effort: None,
            timeout: DEFAULT_TIMEOUT,
            repos: Vec::new(),
            cache_provider: None,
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
    /// Nothing cached, or no provider id to key the cache by.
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
    /// No provider is configured or ready, and nothing is cached.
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

/// What one flight settles on, without the caller's fallback, which each
/// caller adds from its own input.
type Outcome = Result<(Narration, Origin), FallbackReason>;

type Flight = Arc<OnceCell<Outcome>>;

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
    /// A narrator that asks `provider` (or, with `None`, only reads the
    /// cache and otherwise falls back) and keeps narrations in `cache`.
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

    /// The cache key for `input` at `level`. The provider id is the ready
    /// provider's, or without one [`NarratorOptions::cache_provider`]; `None`
    /// when there is neither.
    pub fn key(&self, input: &SlotInput, level: ReaderLevel) -> Option<CacheKey> {
        let o = &self.inner.options;
        let provider = match &self.inner.provider {
            Some(p) => p.id().to_owned(),
            None => o.cache_provider.clone()?,
        };
        Some(CacheKey {
            slot: input.slot.clone(),
            content_hash: input.content_hash(),
            prompt_version: PROMPT_VERSION.to_owned(),
            provider,
            model: o.model.clone().unwrap_or_else(|| DEFAULT_MODEL.to_owned()),
            level,
            language: prompt::language_tag(&o.language).to_owned(),
        })
    }

    /// What the cache holds for `input` at `level`: fresh, stale, or
    /// nothing. Never calls the provider. Reads the cache on the calling
    /// thread.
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
    /// fallback comes back with the reason. It never returns a stale
    /// narration; to show one while no new one can be written, call
    /// [`Narrator::lookup`] on a fallback.
    pub async fn narrate(&self, input: &SlotInput, level: ReaderLevel) -> Content {
        let outcome = self.outcome(input, level).await;
        match outcome {
            Ok((narration, origin)) => Content::Narration { narration, origin },
            Err(reason) => Content::Fallback {
                fallback: input.fallback.clone(),
                reason,
            },
        }
    }

    async fn outcome(&self, input: &SlotInput, level: ReaderLevel) -> Outcome {
        let Some(key) = self.key(input, level) else {
            return Err(FallbackReason::NoProvider);
        };
        if let Some(narration) = self.cached(&key).await {
            return Ok((narration, Origin::Cache));
        }
        let Some(provider) = self.inner.provider.clone() else {
            return Err(FallbackReason::NoProvider);
        };
        if input.sources.is_empty() {
            return Err(FallbackReason::NoSource);
        }
        let flight = self.join(&key);
        // The guard holds its cell until it is dropped.
        match flight.cell.as_deref() {
            Some(cell) => cell
                .get_or_init(|| self.generate(provider.as_ref(), input, level, &key))
                .await
                .clone(),
            None => Err(FallbackReason::NoProvider),
        }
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
            cell: Some(cell),
        }
    }

    /// The narration cached under `key`, read off the async threads, since
    /// the store may wait on a database lock. A failed read is a miss.
    async fn cached(&self, key: &CacheKey) -> Option<Narration> {
        let cache = Arc::clone(&self.inner.cache);
        let key = key.clone();
        tokio::task::spawn_blocking(move || cache.get(&key).ok().flatten())
            .await
            .ok()
            .flatten()
    }

    async fn generate(
        &self,
        provider: &dyn Provider,
        input: &SlotInput,
        level: ReaderLevel,
        key: &CacheKey,
    ) -> Outcome {
        // A flight that ended between our cache read and joining has cached
        // its answer.
        if let Some(narration) = self.cached(key).await {
            return Ok((narration, Origin::Cache));
        }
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
        req = req.repos(o.repos.iter().cloned());
        let output = match provider.complete(req).await {
            Ok(r) => r.output,
            Err(e) => {
                return Err(FallbackReason::AgentFailed {
                    provider: e.provider().to_owned(),
                    message: e.to_string(),
                });
            }
        };
        let Some(mut narration) = validate(&output, &input.sources).narration else {
            return Err(FallbackReason::NoCitedSentence {
                provider: provider.id().to_owned(),
            });
        };
        narration.sentences.truncate(level.max_sentences());
        // A failed write only means the next call asks again.
        let cache = Arc::clone(&self.inner.cache);
        let (k, n) = (key.clone(), narration.clone());
        let _ = tokio::task::spawn_blocking(move || cache.put(&k, &n)).await;
        Ok((narration, Origin::Agent))
    }
}

/// One caller's share of a flight. When the last caller leaves, or the
/// answer is in, the flight is removed so a later call reads the cache or
/// starts afresh.
struct FlightGuard<'a> {
    narrator: &'a Narrator,
    key: CacheKey,
    cell: Option<Flight>,
}

impl Drop for FlightGuard<'_> {
    fn drop(&mut self) {
        let mut map = self
            .narrator
            .inner
            .in_flight
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let Some(cell) = self.cell.take() else {
            return;
        };
        let ours = map.get(&self.key).is_some_and(|c| Arc::ptr_eq(c, &cell));
        let done = cell.initialized();
        // Every clone is made and dropped under this lock, so once ours is
        // gone a count of one means only the map still holds the flight.
        drop(cell);
        if ours
            && (done
                || map
                    .get(&self.key)
                    .is_some_and(|c| Arc::strong_count(c) == 1))
        {
            map.remove(&self.key);
        }
    }
}

#[cfg(test)]
mod tests;
