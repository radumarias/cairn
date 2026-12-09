//! SQLite storage for everything Cairn remembers: narration cache, progress,
//! notes and settings. Callers never see SQL.

pub mod bundle;

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use cairn_core::{Progress, ProgressState, StepId};
use rusqlite::{Connection, OptionalExtension, params};

/// Embedded migrations, applied in order; the index plus one is the schema version.
const MIGRATIONS: &[&str] = &["
CREATE TABLE narration (
    content_hash   TEXT NOT NULL,
    prompt_version TEXT NOT NULL,
    provider       TEXT NOT NULL,
    model          TEXT NOT NULL,
    level          TEXT NOT NULL,
    language       TEXT NOT NULL,
    text           TEXT NOT NULL,
    PRIMARY KEY (content_hash, prompt_version, provider, model, level, language)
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

/// Errors from the store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The database failed.
    #[error("store database error: {0}")]
    Db(#[from] rusqlite::Error),
    /// The `.cairn` directory could not be created.
    #[error("store io error: {0}")]
    Io(#[from] std::io::Error),
    /// The database was written by a newer Cairn.
    #[error("database schema version {0} is newer than this build supports")]
    TooNew(usize),
    /// A setting name looks like a credential; Cairn never stores those.
    #[error("setting name {0:?} looks like a credential and is refused")]
    CredentialSetting(String),
    /// A stored progress state is not one this build knows.
    #[error("unknown progress state {0:?}")]
    BadState(String),
}

/// The full key of a cached narration. All six fields must match to hit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NarrationKey {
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
    pub fn open(repo: &Path) -> Result<Self, StoreError> {
        let dir = repo.join(".cairn");
        std::fs::create_dir_all(&dir)?;
        Self::open_file(&dir.join("cairn.db"))
    }

    fn open_file(path: &Path) -> Result<Self, StoreError> {
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        migrate(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Look up a narration by its full key.
    pub fn get_narration(&self, k: &NarrationKey) -> Result<Option<String>, StoreError> {
        Ok(self
            .conn()
            .query_row(
                "SELECT text FROM narration WHERE content_hash=?1 AND prompt_version=?2 \
                 AND provider=?3 AND model=?4 AND level=?5 AND language=?6",
                params![
                    k.content_hash,
                    k.prompt_version,
                    k.provider,
                    k.model,
                    k.level,
                    k.language
                ],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Store a narration, replacing one with the same key.
    pub fn put_narration(&self, k: &NarrationKey, text: &str) -> Result<(), StoreError> {
        self.conn().execute(
            "INSERT OR REPLACE INTO narration VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                k.content_hash,
                k.prompt_version,
                k.provider,
                k.model,
                k.level,
                k.language,
                text
            ],
        )?;
        Ok(())
    }

    /// Record or update a learner's progress on a step.
    pub fn set_progress(&self, p: &Progress) -> Result<(), StoreError> {
        self.conn().execute(
            "INSERT OR REPLACE INTO progress VALUES (?1,?2,?3,?4)",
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

    /// Set the note on a node; an empty body removes it.
    pub fn set_note(&self, node_id: &str, body: &str) -> Result<(), StoreError> {
        let conn = self.conn();
        if body.is_empty() {
            conn.execute("DELETE FROM note WHERE node_id=?1", [node_id])?;
        } else {
            conn.execute(
                "INSERT OR REPLACE INTO note VALUES (?1,?2)",
                params![node_id, body],
            )?;
        }
        Ok(())
    }

    /// The note on a node, if any.
    pub fn get_note(&self, node_id: &str) -> Result<Option<String>, StoreError> {
        Ok(self
            .conn()
            .query_row("SELECT body FROM note WHERE node_id=?1", [node_id], |r| {
                r.get(0)
            })
            .optional()?)
    }

    /// Set a setting. Names that look like credentials are refused (R2).
    pub fn set_setting(&self, name: &str, value: &str) -> Result<(), StoreError> {
        let lower = name.to_ascii_lowercase();
        if ["key", "token", "secret", "password", "credential"]
            .iter()
            .any(|w| lower.contains(w))
        {
            return Err(StoreError::CredentialSetting(name.into()));
        }
        self.conn().execute(
            "INSERT OR REPLACE INTO setting VALUES (?1,?2)",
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
        let variants: [fn(&mut NarrationKey); 6] = [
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

        s.set_note("n", "hello").unwrap();
        assert_eq!(s.get_note("n").unwrap().as_deref(), Some("hello"));
        s.set_note("n", "").unwrap();
        assert_eq!(s.get_note("n").unwrap(), None);
    }

    #[test]
    fn no_credentials_stored() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path()).unwrap();
        for name in ["api_key", "OPENAI_TOKEN", "secret"] {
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
}
