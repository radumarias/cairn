use std::collections::BTreeMap;

use crate::Note;

/// Storage abstraction, implemented by `MemoryStore`.
pub trait Store {
    fn save(&mut self, title: &str, body: &str) -> Result<Note, String>;
    fn load(&self, id: u64) -> Result<&Note, String>;
}

#[derive(Default)]
pub struct MemoryStore {
    last_id: u64,
    notes: BTreeMap<u64, Note>,
}

impl MemoryStore {
    pub fn empty() -> Self {
        MemoryStore::default()
    }
}

impl Store for MemoryStore {
    fn save(&mut self, title: &str, body: &str) -> Result<Note, String> {
        self.last_id += 1;
        let note = Note {
            id: self.last_id,
            title: title.trim().to_string(),
            body: body.to_string(),
        };
        self.notes.insert(note.id, note.clone());
        Ok(note)
    }

    fn load(&self, id: u64) -> Result<&Note, String> {
        self.notes.get(&id).ok_or_else(|| format!("no note {id}"))
    }
}
