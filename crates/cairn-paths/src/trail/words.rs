//! Small words and numbers, as a lesson says them.

use cairn_core::NodeKind;

use super::index::extension;

/// `three`, and digits from eleven on.
pub(super) fn number(n: usize) -> String {
    const WORDS: [&str; 11] = [
        "no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    WORDS.get(n).map_or_else(|| n.to_string(), |w| (*w).into())
}

/// `three files`.
pub(super) fn count(n: usize, one: &str) -> String {
    let s = if n == 1 { "" } else { "s" };
    format!("{} {one}{s}", number(n))
}

/// `a function`, `an enum`.
pub(super) fn a(word: &str) -> String {
    let an = word.starts_with(['a', 'e', 'i', 'o', 'u', 'A', 'E', 'I', 'O', 'U']);
    format!("{} {word}", if an { "an" } else { "a" })
}

/// The text with a capital at its start. Code keeps its own case.
pub(super) fn capital(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() => {
            format!("{}{}", first.to_ascii_uppercase(), chars.as_str())
        }
        _ => text.to_owned(),
    }
}

/// `` `name` ``.
pub(super) fn code(name: &str) -> String {
    format!("`{name}`")
}

/// `a, b and c`.
pub(super) fn list<T: AsRef<str>>(items: &[T]) -> String {
    match items {
        [] => String::new(),
        [one] => one.as_ref().to_owned(),
        [first @ .., last] => {
            let first: Vec<&str> = first.iter().map(AsRef::as_ref).collect();
            format!("{} and {}", first.join(", "), last.as_ref())
        }
    }
}

/// What the language of the file calls such a thing.
pub(super) fn kind(kind: NodeKind, path: &str) -> &'static str {
    let rust = extension(path) == "rs";
    match kind {
        NodeKind::Function => "function",
        NodeKind::Method => "method",
        NodeKind::Struct if rust => "struct",
        NodeKind::Struct => "class",
        NodeKind::Enum => "enum",
        NodeKind::Variant => "enum variant",
        NodeKind::Trait if rust => "trait",
        NodeKind::Trait => "interface",
        NodeKind::Impl => "block of methods",
        NodeKind::Const => "constant",
        NodeKind::Type => "type alias",
        NodeKind::Macro => "macro",
        NodeKind::Module => "module",
        NodeKind::Test => "test",
        NodeKind::File => "file",
        NodeKind::External | NodeKind::Unknown => "name",
    }
}

/// What a function gives back, as its signature says it. `None` when it gives
/// back nothing, does not say, or was cut off.
pub(super) fn returned(signature: &str) -> Option<&str> {
    if signature.ends_with('…') {
        return None;
    }
    let bytes = signature.as_bytes();
    let mut depth = 0_i32;
    let mut parameters = false;
    let mut start = None;
    for (i, b) in bytes.iter().enumerate() {
        let before = i.checked_sub(1).map(|j| bytes[j]);
        match b {
            b'(' | b'[' | b'{' | b'<' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                parameters |= *b == b')' && depth == 0;
            }
            b'>' if before == Some(b'-') && depth == 0 && parameters => {
                start = Some(i + 1);
                break;
            }
            b'>' if !matches!(before, Some(b'-' | b'=')) => depth -= 1,
            // TypeScript: `function area(s: Shape): number`.
            b':' if depth == 0 && parameters && bytes.get(i + 1) != Some(&b':') => {
                start = Some(i + 1);
                break;
            }
            _ => {}
        }
    }
    let text = &signature[start?..];
    let text = text.split(" where ").next().unwrap_or(text);
    let text = text.trim().trim_end_matches(['{', ':']);
    let text = text.strip_suffix("=>").unwrap_or(text).trim();
    let nothing = ["", "()", "!", "None", "NoReturn", "void", "never"];
    (!nothing.contains(&text)).then_some(text)
}

/// A name as part of an address: letters, digits and `_`, with `-` between.
pub(super) fn slug(name: &str) -> String {
    let words = name.split(|c: char| !c.is_alphanumeric() && c != '_');
    let words: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        "x".to_owned()
    } else {
        words.join("-")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_lists_read_like_words() {
        assert_eq!(count(1, "file"), "one file");
        assert_eq!(count(12, "file"), "12 files");
        assert_eq!(a("enum"), "an enum");
        assert_eq!(list(&["a", "b", "c"]), "a, b and c");
        assert_eq!(list(&["a"]), "a");
        assert_eq!(capital("`x` is"), "`x` is");
        assert_eq!(capital("three files"), "Three files");
    }

    #[test]
    fn a_signature_says_what_comes_back() {
        for (signature, back) in [
            (
                "fn a(x: u8) -> Result<(), Error>",
                Some("Result<(), Error>"),
            ),
            (
                "fn a<F: Fn(u8) -> u8>(f: F) -> Box<dyn Fn() -> u8>",
                Some("Box<dyn Fn() -> u8>"),
            ),
            ("fn a(f: fn() -> u8)", None),
            ("fn a<T>(t: T) -> T where T: Copy", Some("T")),
            ("fn main()", None),
            ("def total(items: list[int]) -> int:", Some("int")),
            ("def total(items):", None),
            ("def main() -> None:", None),
            ("function area(shape: Shape): number", Some("number")),
            ("const area = (shape: Shape): number =>", Some("number")),
            ("fn long(a: u8) -> Result<…", None),
        ] {
            assert_eq!(returned(signature), back, "{signature}");
        }
    }

    #[test]
    fn a_slug_keeps_letters_digits_and_underscores() {
        assert_eq!(slug("MemoryStore::save"), "MemoryStore-save");
        assert_eq!(slug("src/a_b.rs"), "src-a_b-rs");
        assert_eq!(slug("::"), "x");
    }
}
