use crate::error::NotesError;
use crate::model::Note;
use crate::store::Store;

/// Generic over the storage backend.
pub struct NoteService<S: Store> {
    store: S,
}

impl<S: Store> NoteService<S> {
    pub fn with_store(store: S) -> Self {
        NoteService { store }
    }

    pub fn create(&mut self, title: &str, body: &str) -> Result<Note, NotesError> {
        self.store.save(title, body)
    }

    pub fn fetch(&self, id: u64) -> Result<Note, NotesError> {
        self.store.load(id).cloned()
    }
}
