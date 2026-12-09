use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub enum NotesError {
    EmptyTitle,
    TitleTooLong(usize),
    NotFound(u64),
    UnknownRoute(String),
    BadId(String),
}

impl fmt::Display for NotesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotesError::EmptyTitle => write!(f, "title is empty"),
            NotesError::TitleTooLong(n) => write!(f, "title has {n} characters"),
            NotesError::NotFound(id) => write!(f, "note {id} not found"),
            NotesError::UnknownRoute(r) => write!(f, "unknown route {r}"),
            NotesError::BadId(s) => write!(f, "bad note id {s:?}"),
        }
    }
}

impl std::error::Error for NotesError {}
