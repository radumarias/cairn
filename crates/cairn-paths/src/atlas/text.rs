//! Names and sentences, as the map and the lessons show them.

/// The longest sentence, in characters. A longer one is cut at a word.
const MAX_SENTENCE: usize = 220;

/// How many characters of a paragraph are read for its first sentence. The rest
/// is for the addresses of its links.
const MAX_PARAGRAPH: usize = 4000;

/// The longest signature, in characters.
const MAX_SIGNATURE: usize = 240;

/// How many characters of a file are searched for its opening comment.
const HEAD: usize = 1500;

/// The name in a label of graphify's: `.route()` is `route`, and `Router<S>`
/// is `Router`. A label that is not a name, such as the text of a comment, is
/// kept.
pub(crate) fn bare_name(label: &str) -> &str {
    let name = label.strip_suffix("()").unwrap_or(label);
    let name = name.strip_prefix('.').unwrap_or(name);
    match name.split_once('<') {
        Some((bare, _)) if name.ends_with('>') && !bare.is_empty() => bare,
        _ => name,
    }
}

/// The first sentence of a comment, on one line. `code` stays in backticks, a
/// link keeps only its text. `None` when there is no text.
pub(crate) fn sentence(doc: &str) -> Option<String> {
    let paragraph = doc
        .lines()
        .map(str::trim)
        .skip_while(|l| l.is_empty())
        .take_while(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let text = without_links(start_of(
        &paragraph.split_whitespace().collect::<Vec<_>>().join(" "),
        MAX_PARAGRAPH,
    ));
    let mut end = text.len();
    // A sentence is at least twenty characters long, so that `e.g. x` or a
    // one-word heading does not end it.
    for (n, (i, c)) in text.char_indices().enumerate() {
        let next = text[i + c.len_utf8()..].chars().next();
        if n >= 20 && matches!(c, '.' | '!' | '?') && next.is_none_or(char::is_whitespace) {
            end = i + c.len_utf8();
            break;
        }
    }
    let text = text[..end].trim();
    (!text.is_empty()).then(|| cut(text, MAX_SENTENCE))
}

/// The first `max` characters of `text`.
fn start_of(text: &str, max: usize) -> &str {
    &text[..text.char_indices().nth(max).map_or(text.len(), |(i, _)| i)]
}

/// `text` in at most `max` characters, cut after a word and marked with `…`.
pub(super) fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let head: String = text.chars().take(max - 1).collect();
    let head = head.rsplit_once(' ').map_or(head.as_str(), |(h, _)| h);
    format!("{}…", head.trim_end())
}

/// `[text](url)` and `` [`Name`] `` as `text` and `` `Name` ``.
fn without_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let tail = &rest[open + 1..];
        let Some(close) = tail.find(']') else {
            rest = &rest[open..];
            break;
        };
        let (inner, after) = (&tail[..close], &tail[close + 1..]);
        let url = after
            .strip_prefix('(')
            .and_then(|a| a.split_once(')').map(|(_, r)| r));
        match url {
            Some(r) if !inner.is_empty() => {
                out.push_str(inner);
                rest = r;
            }
            _ if inner.len() > 2 && inner.starts_with('`') && inner.ends_with('`') => {
                out.push_str(inner);
                rest = after;
            }
            _ => {
                out.push('[');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A declaration on one line, without the spaces a formatter leaves when it
/// spreads the parameters over several.
pub(super) fn signature(text: &str) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    cut(&one.replace("( ", "(").replace(", )", ")"), MAX_SIGNATURE)
}

/// One sentence that says what a file is, from the comment it opens with, or
/// from the first paragraph of a Markdown page.
pub(super) fn opening(path: &str, text: &str) -> Option<String> {
    let ext = path
        .rsplit('/')
        .next()?
        .rsplit_once('.')
        .map_or("", |(_, e)| e)
        .to_ascii_lowercase();
    if matches!(ext.as_str(), "md" | "mdx" | "markdown") {
        return markdown(text);
    }
    let head = start_of(text, HEAD);
    let mut body = head.trim_start_matches('\u{feff}').trim_start();
    if body.starts_with("<script")
        && let Some((_, rest)) = body.split_once('>')
    {
        body = rest.trim_start();
    }
    let hash = !matches!(ext.as_str(), "json" | "cfg" | "rs" | "ts" | "svelte");
    if body.starts_with("#!") && hash {
        body = body.split_once('\n')?.1;
    }
    let block = |open: &str, close: &str| {
        let inner = body.strip_prefix(open)?.split_once(close)?.0;
        let lines = inner
            .lines()
            .map(|l| l.trim().trim_start_matches(['*', '!']));
        sentence(&lines.collect::<Vec<_>>().join("\n"))
    };
    let lines = |mark: &str, not: &[char]| {
        let lines: Vec<&str> = body
            .lines()
            .map(str::trim)
            .map_while(|l| {
                let rest = l.strip_prefix(mark)?;
                (!rest.starts_with(not)).then(|| rest.trim_start_matches(['/', '!']).trim())
            })
            .collect();
        sentence(&lines.join("\n"))
    };
    match body {
        b if b.starts_with("/*") => block("/*", "*/"),
        b if b.starts_with("//") => lines("//", &[]),
        b if b.starts_with("<!--") => block("<!--", "-->"),
        b if b.starts_with("(*") => block("(*", "*)"),
        b if b.starts_with("/-") => block("/-", "-/"),
        b if b.starts_with("\"\"\"") => block("\"\"\"", "\"\"\""),
        b if b.starts_with("--") && matches!(ext.as_str(), "sql" | "lua" | "hs") => {
            lines("--", &[])
        }
        b if b.starts_with('#') && hash => lines("#", &['[', '!']),
        _ => None,
    }
}

fn markdown(text: &str) -> Option<String> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let body = match text.strip_prefix("---\n") {
        Some(rest) => rest.split_once("\n---\n").map_or(rest, |(_, b)| b),
        None => &text,
    };
    let start = body.lines().position(|l| {
        !l.trim().is_empty()
            && !l
                .trim_start()
                .starts_with(['#', '>', '!', '[', '<', '|', '-', '*'])
    })?;
    let lines: Vec<&str> = body.lines().skip(start).collect();
    sentence(&lines.join("\n").replace("**", "").replace("__", ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_lose_what_graphify_adds() {
        for (label, name) in [
            (".route()", "route"),
            ("Router<S>", "Router"),
            ("main()", "main"),
            (".gitignore", "gitignore"),
            ("impl<T> Store", "impl<T> Store"),
        ] {
            assert_eq!(bare_name(label), name);
        }
    }

    #[test]
    fn a_sentence_ends_at_its_end_and_keeps_code() {
        assert_eq!(
            sentence("Reads a [`Node`] and\nits [text](https://x.y). Then more.\n\nLater.")
                .as_deref(),
            Some("Reads a `Node` and its text.")
        );
        assert_eq!(
            sentence("Cairn. It teaches a codebase.").as_deref(),
            Some("Cairn. It teaches a codebase.")
        );
        assert_eq!(sentence("\n \n"), None);
        assert_eq!(
            sentence("An array [1, 2] stays.").as_deref(),
            Some("An array [1, 2] stays.")
        );
        let long = sentence(&"word ".repeat(100)).expect("a sentence");
        assert!(long.chars().count() <= MAX_SENTENCE && long.ends_with("word…"));
    }

    /// Each `[` looks for its end, so a long row of them must not be read whole.
    #[test]
    fn a_paragraph_is_read_only_so_far() {
        let row = format!("An odd page {}", "[é".repeat(1_000_000));
        let said = sentence(&row).expect("a sentence");
        assert!(said.starts_with("An odd page"));
        assert!(said.chars().count() <= MAX_SENTENCE);
        assert_eq!(start_of("éa", 1), "é");
        assert_eq!(start_of("éa", 9), "éa");
    }

    #[test]
    fn a_file_says_what_it_is_in_its_opening_comment() {
        for (path, text, want) in [
            (
                "a.rs",
                "//! Reads the graph.\n//! And more here.\n\nuse x;\n",
                "Reads the graph. And more here.",
            ),
            (
                "a.ts",
                "/**\n * Draws the map of a codebase.\n * @module\n */\n",
                "Draws the map of a codebase.",
            ),
            (
                "A.svelte",
                "<script lang=\"ts\">\n  // One row of the list of files.\n  let x;",
                "One row of the list of files.",
            ),
            (
                "run.sh",
                "#!/bin/sh\n# Runs the checks of the project.\nset -e\n",
                "Runs the checks of the project.",
            ),
            (
                "a.py",
                "\"\"\"Loads the plans of a team.\"\"\"\nimport os\n",
                "Loads the plans of a team.",
            ),
            (
                "README.md",
                "# Title\n\n> note\n\nA **tiny** key-value service.\n",
                "A tiny key-value service.",
            ),
        ] {
            assert_eq!(opening(path, text).as_deref(), Some(want), "{path}");
        }
        assert_eq!(opening("a.rs", "#![allow(x)]\nfn main() {}"), None);
        assert_eq!(opening("a.json", "{}"), None);
        assert_eq!(opening("empty.py", ""), None);
        assert_eq!(opening("bang.sh", "#!/bin/sh"), None);
    }

    #[test]
    fn a_signature_fits_on_one_line() {
        assert_eq!(
            signature("fn a(\n    x: u8,\n    y: u8,\n) -> u8"),
            "fn a(x: u8, y: u8) -> u8"
        );
    }
}
