use crate::error::NotesError;

pub const MAX_TITLE: usize = 40;

/// Leaf of the request flow: pure, calls nothing else in the crate.
pub fn check_title(title: &str) -> Result<(), NotesError> {
    let n = title.trim().chars().count();
    if n == 0 {
        Err(NotesError::EmptyTitle)
    } else if n > MAX_TITLE {
        Err(NotesError::TitleTooLong(n))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_title() {
        assert_eq!(check_title("  "), Err(NotesError::EmptyTitle));
    }
}
