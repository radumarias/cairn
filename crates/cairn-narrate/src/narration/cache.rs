//! The narration cache: its key, the [`NarrationCache`] trait, and the two
//! implementations, the SQLite [`Store`] and [`MemoryCache`].

use std::collections::HashMap;
use std::sync::Mutex;

use cairn_core::{Narration, NarrationSlot};
use cairn_store::{NarrationKey, Store};

use super::level::ReaderLevel;

/// The model name in a key when the developer's own configured model applies.
pub const DEFAULT_MODEL: &str = "default";

/// The content hash under which the store keeps, for each slot and the rest
/// of a key, the hash of the narration written last; the row's text is that
/// hash, not a narration. Real hashes are hex, so this never collides with
/// one. Whatever reads the store's narration rows directly (an export) must
/// skip these rows.
pub const LATEST_HASH_MARKER: &str = "@latest";

const LATEST: &str = LATEST_HASH_MARKER;

/// The key of one cached narration, as ARCHITECTURE.md defines it. Every field
/// must match for a hit.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CacheKey {
    /// The slot the narration fills.
    pub slot: NarrationSlot,
    /// [`SlotInput::content_hash`](super::input::SlotInput::content_hash):
    /// the source shown to the model.
    pub content_hash: String,
    /// [`PROMPT_VERSION`](super::prompt::PROMPT_VERSION).
    pub prompt_version: String,
    /// The provider id, such as `claude-code`.
    pub provider: String,
    /// The model asked for, or [`DEFAULT_MODEL`].
    pub model: String,
    /// The reader level.
    pub level: ReaderLevel,
    /// The language tag of the narration.
    pub language: String,
}

impl CacheKey {
    /// The same key for another content hash.
    pub fn with_hash(&self, content_hash: impl Into<String>) -> CacheKey {
        CacheKey {
            content_hash: content_hash.into(),
            ..self.clone()
        }
    }

    fn store_key(&self) -> NarrationKey {
        NarrationKey {
            slot: self.slot.clone(),
            content_hash: self.content_hash.clone(),
            prompt_version: self.prompt_version.clone(),
            provider: self.provider.clone(),
            model: self.model.clone(),
            level: self.level.as_str().to_owned(),
            language: self.language.clone(),
        }
    }
}

/// A cache read or write failed. The narrator treats a failed read as a miss
/// and a failed write as not cached; neither reaches the reader.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("narration cache: {0}")]
pub struct CacheError(pub String);

/// Where narrations are kept between calls.
pub trait NarrationCache: Send + Sync + std::fmt::Debug {
    /// The narration stored under exactly `key`.
    fn get(&self, key: &CacheKey) -> Result<Option<Narration>, CacheError>;

    /// Stores `narration` under `key`, and records `key.content_hash` as the
    /// latest hash for the key's other fields.
    fn put(&self, key: &CacheKey, narration: &Narration) -> Result<(), CacheError>;

    /// The content hash of the narration last [`put`](Self::put) for the
    /// key's fields other than its hash. Tells a stale narration from none.
    fn latest_hash(&self, key: &CacheKey) -> Result<Option<String>, CacheError>;
}

/// The SQLite store. A narration is kept as its JSON. Beside it, a row whose
/// content hash is [`LATEST_HASH_MARKER`] holds the hash written last, for the
/// stale lookup. A hit marks that row as used too, so pruning by age keeps
/// it as long as its narration.
impl NarrationCache for Store {
    fn get(&self, key: &CacheKey) -> Result<Option<Narration>, CacheError> {
        let text = self
            .get_narration(&key.store_key())
            .map_err(|e| CacheError(e.to_string()))?;
        // A row this build cannot read is a miss, not an error.
        let found = text
            .and_then(|t| serde_json::from_str::<Narration>(&t).ok())
            .filter(|n| !n.sentences.is_empty());
        if found.is_some() {
            let _ = self.get_narration(&key.with_hash(LATEST).store_key());
        }
        Ok(found)
    }

    fn put(&self, key: &CacheKey, narration: &Narration) -> Result<(), CacheError> {
        let json = serde_json::to_string(narration).map_err(|e| CacheError(e.to_string()))?;
        self.put_narration(&key.store_key(), &json)
            .and_then(|()| {
                self.put_narration(&key.with_hash(LATEST).store_key(), &key.content_hash)
            })
            .map_err(|e| CacheError(e.to_string()))
    }

    fn latest_hash(&self, key: &CacheKey) -> Result<Option<String>, CacheError> {
        self.get_narration(&key.with_hash(LATEST).store_key())
            .map_err(|e| CacheError(e.to_string()))
    }
}

/// A cache in memory, for tests and for runs that keep nothing.
#[derive(Debug, Default)]
pub struct MemoryCache {
    entries: Mutex<HashMap<CacheKey, Narration>>,
    latest: Mutex<HashMap<CacheKey, String>>,
}

impl MemoryCache {
    /// An empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// How many narrations are stored.
    pub fn len(&self) -> usize {
        self.entries.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// Whether nothing is stored.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl NarrationCache for MemoryCache {
    fn get(&self, key: &CacheKey) -> Result<Option<Narration>, CacheError> {
        Ok(self
            .entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .cloned())
    }

    fn put(&self, key: &CacheKey, narration: &Narration) -> Result<(), CacheError> {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.clone(), narration.clone());
        self.latest
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.with_hash(LATEST), key.content_hash.clone());
        Ok(())
    }

    fn latest_hash(&self, key: &CacheKey) -> Result<Option<String>, CacheError> {
        Ok(self
            .latest
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key.with_hash(LATEST))
            .cloned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cairn_core::{Citation, Sentence, SlotKind};

    fn key(hash: &str) -> CacheKey {
        CacheKey {
            slot: NarrationSlot {
                kind: SlotKind::Node,
                id: "n".into(),
            },
            content_hash: hash.into(),
            prompt_version: "narrate-1".into(),
            provider: "scripted".into(),
            model: DEFAULT_MODEL.into(),
            level: ReaderLevel::Intermediate,
            language: "en".into(),
        }
    }

    fn narration(text: &str) -> Narration {
        Narration {
            sentences: vec![Sentence {
                text: text.into(),
                citations: vec![Citation {
                    file: "a.rs".into(),
                    line: 1,
                }],
            }],
        }
    }

    fn round_trip(cache: &dyn NarrationCache) {
        assert_eq!(cache.get(&key("h1")).unwrap(), None);
        assert_eq!(cache.latest_hash(&key("h1")).unwrap(), None);
        cache.put(&key("h1"), &narration("one")).unwrap();
        assert_eq!(cache.get(&key("h1")).unwrap(), Some(narration("one")));
        assert_eq!(cache.get(&key("h2")).unwrap(), None);
        assert_eq!(
            cache.latest_hash(&key("h2")).unwrap().as_deref(),
            Some("h1")
        );
        cache.put(&key("h2"), &narration("two")).unwrap();
        assert_eq!(
            cache.latest_hash(&key("h1")).unwrap().as_deref(),
            Some("h2")
        );
        assert_eq!(cache.get(&key("h1")).unwrap(), Some(narration("one")));
        // Every other field of the key separates entries.
        let mut other = key("h2");
        other.level = ReaderLevel::Expert;
        assert_eq!(cache.get(&other).unwrap(), None);
        assert_eq!(cache.latest_hash(&other).unwrap(), None);
        let mut other = key("h2");
        other.model = "opus".into();
        assert_eq!(cache.get(&other).unwrap(), None);
    }

    #[test]
    fn memory_cache_round_trips() {
        let c = MemoryCache::new();
        round_trip(&c);
        assert_eq!(c.len(), 2);
    }

    #[test]
    fn store_round_trips_and_survives_reopening() {
        let dir = tempfile::tempdir().unwrap();
        round_trip(&Store::open(dir.path()).unwrap());
        let again = Store::open(dir.path()).unwrap();
        assert_eq!(again.get(&key("h2")).unwrap(), Some(narration("two")));
    }

    #[test]
    fn unreadable_store_rows_are_misses() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        s.put_narration(&key("h1").store_key(), "not json").unwrap();
        assert_eq!(NarrationCache::get(&s, &key("h1")).unwrap(), None);
        s.put_narration(&key("h2").store_key(), r#"{"sentences":[]}"#)
            .unwrap();
        assert_eq!(NarrationCache::get(&s, &key("h2")).unwrap(), None);
    }
}
