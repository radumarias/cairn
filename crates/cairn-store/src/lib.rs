//! SQLite storage for everything Cairn remembers: narration cache, progress,
//! notes and settings. Callers never see SQL.

pub mod bundle;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cairn_core::{NarrationSlot, NodeId, Progress, ProgressState, SlotKind, StepId};
use rusqlite::{Connection, OptionalExtension, params};

/// Embedded migrations, applied in order; the index plus one is the schema version.
const MIGRATIONS: &[&str] = &["
CREATE TABLE narration (
    slot_kind      TEXT NOT NULL,
    slot_id        TEXT NOT NULL,
    content_hash   TEXT NOT NULL,
    prompt_version TEXT NOT NULL,
    provider       TEXT NOT NULL,
    model          TEXT NOT NULL,
    level          TEXT NOT NULL,
    language       TEXT NOT NULL,
    text           TEXT NOT NULL,
    touched_at     INTEGER NOT NULL,
    PRIMARY KEY (slot_kind, slot_id, content_hash, prompt_version, provider, model, level, language)
);
CREATE TABLE progress (
    learner      TEXT NOT NULL,
    step         TEXT NOT NULL,
    state        TEXT NOT NULL,
    content_hash TEXT,
    PRIMARY KEY (learner, step)
);
CREATE TABLE note (
    node_id TEXT PRIMARY KEY,
    body    TEXT NOT NULL
);
CREATE TABLE setting (
    name  TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"];

/// A database failure. It carries SQLite's error text but never the SQL.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct DbError {
    message: String,
    busy: bool,
}

impl DbError {
    /// True when the database was locked by another connection.
    pub fn is_busy(&self) -> bool {
        self.busy
    }
}

impl From<rusqlite::Error> for DbError {
    fn from(e: rusqlite::Error) -> Self {
        use rusqlite::Error as E;
        let (message, busy) = match &e {
            E::SqliteFailure(f, _) | E::SqlInputError { error: f, .. } => (
                f.to_string(),
                f.code == rusqlite::ErrorCode::DatabaseBusy
                    || f.code == rusqlite::ErrorCode::DatabaseLocked,
            ),
            E::QueryReturnedNoRows => ("query returned no rows".to_owned(), false),
            _ => ("database error".to_owned(), false),
        };
        Self { message, busy }
    }
}

/// Errors from the store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The database failed.
    #[error("store database error: {0}")]
    Db(#[from] DbError),
    /// The `.cairn` directory could not be created.
    #[error("store io error: {0}")]
    Io(#[from] std::io::Error),
    /// The repository directory does not exist.
    #[error("repository directory {0} does not exist")]
    NoRepo(PathBuf),
    /// The database was written by a newer Cairn.
    #[error("database schema version {0} is newer than this build supports")]
    TooNew(usize),
    /// The database could not be put into WAL mode.
    #[error("could not enable WAL journal mode (got {0:?})")]
    NoWal(String),
    /// A setting name looks like a credential; Cairn never stores those.
    #[error("setting name {0:?} looks like a credential and is refused")]
    CredentialSetting(String),
    /// A setting value looks like a credential; Cairn never stores those.
    #[error("value of setting {0:?} looks like a credential and is refused")]
    CredentialValue(String),
    /// A stored progress state is not one this build knows.
    #[error("unknown progress state {0:?}")]
    BadState(String),
}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Db(e.into())
    }
}

/// The full key of a cached narration. All seven fields must match to hit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NarrationKey {
    /// Where the narration appears, so identical code in two places is cached
    /// separately. For a file span use a [`SlotKind::Node`] slot with the file path.
    pub slot: NarrationSlot,
    /// Content hash of the source span.
    pub content_hash: String,
    /// Version of the prompt.
    pub prompt_version: String,
    /// Provider id.
    pub provider: String,
    /// Model name.
    pub model: String,
    /// Reader level.
    pub level: String,
    /// Language of the narration.
    pub language: String,
}

/// Handle to the database. Open one per thread or share it; both work.
#[derive(Debug)]
pub struct Store {
    conn: Mutex<Connection>,
}

fn state_str(s: ProgressState) -> &'static str {
    match s {
        ProgressState::Read => "read",
        ProgressState::Passed => "passed",
        ProgressState::Failed => "failed",
        ProgressState::Stale => "stale",
    }
}

fn slot_kind_str(k: SlotKind) -> &'static str {
    match k {
        SlotKind::Node => "node",
        SlotKind::Step => "step",
        SlotKind::Area => "area",
        SlotKind::PathIntro => "path_intro",
    }
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Words that mark a credential wherever they appear in a name.
const DENY_WORDS: &[&str] = &[
    "secret",
    "password",
    "passwd",
    "pwd",
    "credential",
    "auth",
    "bearer",
];

/// Words that mark a credential only when they end the name, so `api_key` and
/// `OPENAI_TOKEN` are refused but `ask_token_budget` is not.
const DENY_LAST_WORDS: &[&str] = &["key", "apikey", "token"];

/// Split a name into lowercase words on `_ - .`, whitespace and camelCase humps.
fn name_words(name: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut prev_lower = false;
    for c in name.chars() {
        if matches!(c, '_' | '-' | '.') || c.is_whitespace() {
            words.push(String::new());
            prev_lower = false;
            continue;
        }
        if c.is_uppercase() && prev_lower {
            words.push(String::new());
        }
        prev_lower = c.is_lowercase() || c.is_ascii_digit();
        words.last_mut().unwrap().extend(c.to_lowercase());
    }
    for w in &mut words {
        w.truncate(w.trim_end_matches(|c: char| c.is_ascii_digit()).len());
    }
    words.retain(|w| !w.is_empty());
    words
}

fn name_looks_secret(name: &str) -> bool {
    let words = name_words(name);
    words.iter().any(|w| DENY_WORDS.contains(&w.as_str()))
        || words
            .last()
            .is_some_and(|w| DENY_LAST_WORDS.contains(&w.as_str()))
}

/// Whether `value` reads like a credential, which [`Store::set_setting`]
/// refuses. A caller that saves several things as one value can look at each of
/// them first, so that one refused thing does not stop the rest.
pub fn value_looks_secret(value: &str) -> bool {
    let v = value.trim();
    let lower = v.to_ascii_lowercase();
    // Prefixed tokens need a plausible length so `sk-SK` (a locale) passes.
    let prefixed = [
        "sk-",
        "ghp_",
        "gho_",
        "ghs_",
        "github_pat_",
        "xoxb-",
        "xoxp-",
        "akia",
    ]
    .iter()
    .any(|p| lower.starts_with(p) && v.len() >= 16 && !v.contains(char::is_whitespace));
    prefixed
        || lower.starts_with("bearer ")
        || v.starts_with("eyJ") && v.matches('.').count() == 2
        || ["api_key=", "token=", "secret=", "password="]
            .iter()
            .any(|p| lower.contains(p))
}

fn parse_state(s: &str) -> Result<ProgressState, StoreError> {
    Ok(match s {
        "read" => ProgressState::Read,
        "passed" => ProgressState::Passed,
        "failed" => ProgressState::Failed,
        "stale" => ProgressState::Stale,
        other => return Err(StoreError::BadState(other.into())),
    })
}

impl Store {
    /// Open `<repo>/.cairn/cairn.db`, creating it and migrating as needed.
    ///
    /// The repository directory must exist; only `.cairn` is created, with a
    /// `.gitignore` that keeps the database out of version control.
    pub fn open(repo: &Path) -> Result<Self, StoreError> {
        if !repo.is_dir() {
            return Err(StoreError::NoRepo(repo.to_owned()));
        }
        let dir = repo.join(".cairn");
        match std::fs::create_dir(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        // Best effort, and never overwrites an existing file.
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.join(".gitignore"))
        {
            let _ = std::io::Write::write_all(&mut f, b"cairn.db*\n");
        }
        Self::open_file(&dir.join("cairn.db"))
    }

    fn open_file(path: &Path) -> Result<Self, StoreError> {
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        // Refuse a newer schema before any pragma that writes.
        let version: usize = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > MIGRATIONS.len() {
            return Err(StoreError::TooNew(version));
        }
        enable_wal(&conn)?;
        migrate(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Look up a narration by its full key and mark it as used.
    pub fn get_narration(&self, k: &NarrationKey) -> Result<Option<String>, StoreError> {
        let conn = self.conn();
        let args = params![
            slot_kind_str(k.slot.kind),
            k.slot.id,
            k.content_hash,
            k.prompt_version,
            k.provider,
            k.model,
            k.level,
            k.language
        ];
        let text: Option<String> = conn
            .query_row(
                "SELECT text FROM narration WHERE slot_kind=?1 AND slot_id=?2 \
                 AND content_hash=?3 AND prompt_version=?4 AND provider=?5 AND model=?6 \
                 AND level=?7 AND language=?8",
                args,
                |r| r.get(0),
            )
            .optional()?;
        if text.is_some() {
            // Best effort: a busy or read-only database still serves the hit.
            let _ = conn.execute(
                "UPDATE narration SET touched_at=?9 WHERE slot_kind=?1 AND slot_id=?2 \
                 AND content_hash=?3 AND prompt_version=?4 AND provider=?5 AND model=?6 \
                 AND level=?7 AND language=?8",
                params![
                    slot_kind_str(k.slot.kind),
                    k.slot.id,
                    k.content_hash,
                    k.prompt_version,
                    k.provider,
                    k.model,
                    k.level,
                    k.language,
                    now_secs()
                ],
            );
        }
        Ok(text)
    }

    /// Store a narration, replacing one with the same key.
    pub fn put_narration(&self, k: &NarrationKey, text: &str) -> Result<(), StoreError> {
        self.conn().execute(
            "INSERT OR REPLACE INTO narration (slot_kind, slot_id, content_hash, \
             prompt_version, provider, model, level, language, text, touched_at) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                slot_kind_str(k.slot.kind),
                k.slot.id,
                k.content_hash,
                k.prompt_version,
                k.provider,
                k.model,
                k.level,
                k.language,
                text,
                now_secs()
            ],
        )?;
        Ok(())
    }

    /// Delete one narration. Returns whether it existed.
    pub fn delete_narration(&self, k: &NarrationKey) -> Result<bool, StoreError> {
        let n = self.conn().execute(
            "DELETE FROM narration WHERE slot_kind=?1 AND slot_id=?2 AND content_hash=?3 \
             AND prompt_version=?4 AND provider=?5 AND model=?6 AND level=?7 AND language=?8",
            params![
                slot_kind_str(k.slot.kind),
                k.slot.id,
                k.content_hash,
                k.prompt_version,
                k.provider,
                k.model,
                k.level,
                k.language
            ],
        )?;
        Ok(n > 0)
    }

    /// Delete every narration not read or written in the last `max_age`.
    /// Returns how many were removed.
    pub fn prune_narrations(&self, max_age: Duration) -> Result<usize, StoreError> {
        let age = i64::try_from(max_age.as_secs()).unwrap_or(i64::MAX);
        let cutoff = now_secs().saturating_sub(age);
        Ok(self
            .conn()
            .execute("DELETE FROM narration WHERE touched_at < ?1", [cutoff])?)
    }

    /// Record or update a learner's progress on a step.
    pub fn set_progress(&self, p: &Progress) -> Result<(), StoreError> {
        self.conn().execute(
            "INSERT OR REPLACE INTO progress (learner, step, state, content_hash) \
             VALUES (?1,?2,?3,?4)",
            params![
                p.learner,
                p.step.as_str(),
                state_str(p.state),
                p.content_hash
            ],
        )?;
        Ok(())
    }

    /// All progress records of one learner, ordered by step id.
    pub fn list_progress(&self, learner: &str) -> Result<Vec<Progress>, StoreError> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT step, state, content_hash FROM progress WHERE learner=?1 ORDER BY step",
        )?;
        let rows = stmt.query_map([learner], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (step, state, content_hash) = row?;
            out.push(Progress {
                learner: learner.to_owned(),
                step: StepId::new(step),
                state: parse_state(&state)?,
                content_hash,
            });
        }
        Ok(out)
    }

    /// Set the note on a node; a blank body removes it.
    pub fn set_note(&self, node: &NodeId, body: &str) -> Result<(), StoreError> {
        let conn = self.conn();
        if body.trim().is_empty() {
            conn.execute("DELETE FROM note WHERE node_id=?1", [node.as_str()])?;
        } else {
            conn.execute(
                "INSERT OR REPLACE INTO note (node_id, body) VALUES (?1,?2)",
                params![node.as_str(), body],
            )?;
        }
        Ok(())
    }

    /// The note on a node, if any.
    pub fn get_note(&self, node: &NodeId) -> Result<Option<String>, StoreError> {
        Ok(self
            .conn()
            .query_row(
                "SELECT body FROM note WHERE node_id=?1",
                [node.as_str()],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Set a setting. Cairn never stores credentials (R3), so names and values
    /// that look like one are refused.
    pub fn set_setting(&self, name: &str, value: &str) -> Result<(), StoreError> {
        if name_looks_secret(name) {
            return Err(StoreError::CredentialSetting(name.into()));
        }
        if value_looks_secret(value) {
            return Err(StoreError::CredentialValue(name.into()));
        }
        self.conn().execute(
            "INSERT OR REPLACE INTO setting (name, value) VALUES (?1,?2)",
            params![name, value],
        )?;
        Ok(())
    }

    /// Read a setting.
    pub fn get_setting(&self, name: &str) -> Result<Option<String>, StoreError> {
        Ok(self
            .conn()
            .query_row("SELECT value FROM setting WHERE name=?1", [name], |r| {
                r.get(0)
            })
            .optional()?)
    }
}

/// Put the database in WAL mode. Switching can fail with BUSY when another
/// connection is doing the same on a fresh file, so check first and retry.
fn enable_wal(conn: &Connection) -> Result<(), StoreError> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let mode: String = conn.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
        if mode.eq_ignore_ascii_case("wal") {
            return Ok(());
        }
        let mut got = String::new();
        match conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| {
            got = r.get(0)?;
            Ok(())
        }) {
            Ok(()) if got.eq_ignore_ascii_case("wal") => return Ok(()),
            Ok(()) => return Err(StoreError::NoWal(got)),
            Err(e) => {
                let e = DbError::from(e);
                if !e.is_busy() || Instant::now() >= deadline {
                    return Err(e.into());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

fn migrate(conn: &mut Connection) -> Result<(), StoreError> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let current: usize = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if current > MIGRATIONS.len() {
        return Err(StoreError::TooNew(current));
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i + 1)?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> NarrationKey {
        NarrationKey {
            slot: NarrationSlot {
                kind: SlotKind::Node,
                id: "n1".into(),
            },
            content_hash: "h1".into(),
            prompt_version: "p1".into(),
            provider: "claude-code".into(),
            model: "m".into(),
            level: "beginner".into(),
            language: "en".into(),
        }
    }

    #[test]
    fn migrates_from_empty_and_reopens() {
        let dir = tempfile::tempdir().unwrap();
        {
            let s = Store::open(dir.path()).unwrap();
            s.set_setting("agent", "claude-code").unwrap();
            s.put_narration(&key(), "text").unwrap();
        }
        assert!(dir.path().join(".cairn/cairn.db").exists());
        let s = Store::open(dir.path()).unwrap();
        assert_eq!(
            s.get_setting("agent").unwrap().as_deref(),
            Some("claude-code")
        );
        assert_eq!(s.get_narration(&key()).unwrap().as_deref(), Some("text"));
        let mode: String = s
            .conn()
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
    }

    #[test]
    fn cache_hits_only_on_full_key() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        s.put_narration(&key(), "text").unwrap();
        let variants: [fn(&mut NarrationKey); 7] = [
            |k| k.slot.id = "n2".into(),
            |k| k.content_hash = "h2".into(),
            |k| k.prompt_version = "p2".into(),
            |k| k.provider = "codex".into(),
            |k| k.model = "other".into(),
            |k| k.level = "expert".into(),
            |k| k.language = "ro".into(),
        ];
        for change in variants {
            let mut k = key();
            change(&mut k);
            assert_eq!(s.get_narration(&k).unwrap(), None);
        }
        assert!(s.get_narration(&key()).unwrap().is_some());
    }

    #[test]
    fn progress_notes_settings() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        let p = Progress {
            learner: cairn_core::LOCAL_LEARNER.into(),
            step: StepId::new("s1"),
            state: ProgressState::Read,
            content_hash: Some("h".into()),
        };
        s.set_progress(&p).unwrap();
        let p2 = Progress {
            state: ProgressState::Passed,
            ..p.clone()
        };
        s.set_progress(&p2).unwrap();
        assert_eq!(s.list_progress("local").unwrap(), vec![p2]);
        assert!(s.list_progress("other").unwrap().is_empty());

        let n = NodeId::new("n");
        s.set_note(&n, "hello").unwrap();
        assert_eq!(s.get_note(&n).unwrap().as_deref(), Some("hello"));
        s.set_note(&n, "  \n").unwrap();
        assert_eq!(s.get_note(&n).unwrap(), None);
    }

    #[test]
    fn no_credentials_stored() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        for name in [
            "api_key",
            "OPENAI_TOKEN",
            "secret",
            "apiKey",
            "db.password",
            "x-auth",
        ] {
            assert!(matches!(
                s.set_setting(name, "x"),
                Err(StoreError::CredentialSetting(_))
            ));
        }
        let cols: Vec<String> = {
            let conn = s.conn();
            let mut stmt = conn
                .prepare(
                    "SELECT m.name || '.' || p.name FROM sqlite_master m, \
                     pragma_table_info(m.name) p WHERE m.type='table'",
                )
                .unwrap();
            stmt.query_map([], |r| r.get(0))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        assert!(!cols.is_empty());
        for c in cols {
            let c = c.to_ascii_lowercase();
            assert!(
                !c.contains("key") && !c.contains("token") && !c.contains("secret"),
                "{c}"
            );
        }
    }

    #[test]
    fn concurrent_readers() {
        let dir = tempfile::tempdir().unwrap();
        Store::open(dir.path())
            .unwrap()
            .put_narration(&key(), "text")
            .unwrap();
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let path = dir.path().to_owned();
                std::thread::spawn(move || {
                    let s = Store::open(&path).unwrap();
                    for _ in 0..50 {
                        assert!(s.get_narration(&key()).unwrap().is_some());
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
    }

    #[test]
    fn setting_names_match_whole_words() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        for name in [
            "max_tokens",
            "ask_token_budget",
            "keyboard_layout",
            "author",
        ] {
            s.set_setting(name, "1")
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }

    #[test]
    fn credential_values_refused() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        for v in [
            "sk-abcdefghijklmnop",
            "sk-ant-api03-abcdefghij",
            "ghp_abcdefghijklmnopqrst",
            "github_pat_abcdefghijkl",
            "token=abc",
            "Bearer abc",
            "OPENAI_API_KEY=abc",
        ] {
            assert!(
                matches!(
                    s.set_setting("note", v),
                    Err(StoreError::CredentialValue(_))
                ),
                "{v}"
            );
        }
        s.set_setting("note", "a skeleton key-less value").unwrap();
        s.set_setting("language", "sk-SK").unwrap();
        assert!(s.set_setting("OPENAI_API_KEY_2", "x").is_err());
        assert_eq!(s.prune_narrations(Duration::MAX).unwrap(), 0);
    }

    #[test]
    fn same_code_in_two_slots_is_cached_separately() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        let mut other = key();
        other.slot.id = "n2".into();
        s.put_narration(&key(), "one").unwrap();
        s.put_narration(&other, "two").unwrap();
        assert_eq!(s.get_narration(&key()).unwrap().as_deref(), Some("one"));
        assert_eq!(s.get_narration(&other).unwrap().as_deref(), Some("two"));
        assert!(s.delete_narration(&other).unwrap());
        assert!(!s.delete_narration(&other).unwrap());
        assert_eq!(s.get_narration(&other).unwrap(), None);
    }

    #[test]
    fn prune_removes_untouched_narrations() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        s.put_narration(&key(), "text").unwrap();
        s.conn()
            .execute("UPDATE narration SET touched_at = touched_at - 1000", [])
            .unwrap();
        // A read refreshes it, so it survives.
        assert!(s.get_narration(&key()).unwrap().is_some());
        assert_eq!(s.prune_narrations(Duration::from_secs(500)).unwrap(), 0);
        s.conn()
            .execute("UPDATE narration SET touched_at = touched_at - 1000", [])
            .unwrap();
        assert_eq!(s.prune_narrations(Duration::from_secs(500)).unwrap(), 1);
        assert_eq!(s.get_narration(&key()).unwrap(), None);
    }

    #[test]
    fn concurrent_open_of_fresh_dir() {
        let dir = tempfile::tempdir().unwrap();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(16));
        let handles: Vec<_> = (0..16)
            .map(|_| {
                let path = dir.path().to_owned();
                let b = barrier.clone();
                std::thread::spawn(move || {
                    b.wait();
                    Store::open(&path).map(|_| ())
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap().unwrap();
        }
    }

    #[test]
    fn too_new_schema_refused_before_wal() {
        let dir = tempfile::tempdir().unwrap();
        let cairn = dir.path().join(".cairn");
        std::fs::create_dir(&cairn).unwrap();
        let db = cairn.join("cairn.db");
        Connection::open(&db)
            .unwrap()
            .pragma_update(None, "user_version", 999)
            .unwrap();
        assert!(matches!(
            Store::open(dir.path()),
            Err(StoreError::TooNew(999))
        ));
        let mode: String = Connection::open(&db)
            .unwrap()
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode, "delete");
    }

    #[test]
    fn open_requires_repo_and_writes_gitignore() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("nope");
        assert!(matches!(Store::open(&missing), Err(StoreError::NoRepo(_))));
        assert!(!missing.exists());
        Store::open(dir.path()).unwrap();
        let ignore = std::fs::read_to_string(dir.path().join(".cairn/.gitignore")).unwrap();
        assert!(ignore.contains("cairn.db*"));
    }

    #[test]
    fn db_errors_carry_no_sql() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        let err = s
            .conn()
            .execute("INSERT INTO nope (secret_col) VALUES (1)", [])
            .map_err(StoreError::from)
            .unwrap_err();
        let msg = err.to_string();
        assert!(
            !msg.contains("secret_col") && !msg.contains("INSERT"),
            "{msg}"
        );
    }
}
