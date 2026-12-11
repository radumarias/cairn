/// Rejects an empty or over-long title.
pub fn check_title(title: &str) -> Result<(), String> {
    let t = title.trim();
    if t.is_empty() {
        return Err("title is empty".into());
    }
    if t.len() > 80 {
        return Err("title is too long".into());
    }
    Ok(())
}
