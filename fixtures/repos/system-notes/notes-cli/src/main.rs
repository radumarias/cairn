mod validate;

use notes_core::Store;
use notes_core::create_note;
use notes_core::store::MemoryStore;

/// Saves the arguments as a note and returns it back with `load`.
fn run_app(args: &[String]) -> Result<String, String> {
    validate::check_args(args)?;
    let mut store = MemoryStore::empty();
    let note = create_note(&mut store, &args[0], &args[1])?;
    let again = store.load(note.id)?;
    Ok(format!("{}: {}", again.id, again.title))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run_app(&args) {
        Ok(line) => println!("{line}"),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_loads() {
        let args = vec!["title".to_string(), "body".to_string()];
        assert_eq!(run_app(&args).unwrap(), "1: title");
    }

    #[test]
    fn needs_two_arguments() {
        assert!(run_app(&[]).is_err());
    }
}
