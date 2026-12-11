//! Core of the notes system: a note type, a storage trait and a validator.

pub mod store;
pub mod validate;

pub use store::Store;

/// A saved note.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u64,
    pub title: String,
    pub body: String,
}

/// Validates the title, then saves the note in `store`.
pub fn create_note<S: Store>(store: &mut S, title: &str, body: &str) -> Result<Note, String> {
    validate::check_title(title)?;
    store.save(title, body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::MemoryStore;

    #[test]
    fn creates_a_note() {
        let mut s = MemoryStore::empty();
        let n = create_note(&mut s, "hi", "body").unwrap();
        assert_eq!(n.id, 1);
        assert_eq!(s.load(1).unwrap().title, "hi");
    }

    #[test]
    fn rejects_empty_title() {
        let mut s = MemoryStore::empty();
        assert!(create_note(&mut s, " ", "x").is_err());
    }
}
