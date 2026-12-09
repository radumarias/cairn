use std::collections::BTreeMap;

use crate::error::NotesError;
use crate::model::Note;
use crate::validate::check_title;

/// Storage abstraction, implemented by `MemoryStore`.
pub trait Store {
    fn insert(&mut self, title: &str, body: &str) -> Result<Note, NotesError>;
    fn get(&self, id: u64) -> Result<&Note, NotesError>;
}

#[derive(Default)]
pub struct MemoryStore {
    next_id: u64,
    notes: BTreeMap<u64, Note>,
}

impl MemoryStore {
    pub fn new() -> Self {
        MemoryStore::default()
    }
}

impl Store for MemoryStore {
    fn insert(&mut self, title: &str, body: &str) -> Result<Note, NotesError> {
        check_title(title)?;
        self.next_id += 1;
        let note = Note {
            id: self.next_id,
            title: title.trim().to_string(),
            body: body.to_string(),
        };
        self.notes.insert(note.id, note.clone());
        Ok(note)
    }

    fn get(&self, id: u64) -> Result<&Note, NotesError> {
        self.notes.get(&id).ok_or(NotesError::NotFound(id))
    }
}
