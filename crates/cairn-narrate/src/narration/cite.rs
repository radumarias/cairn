//! The citation validator: keeps only sentences whose every citation points
//! at a line the model was shown.

use cairn_core::{Citation, Narration, Sentence};
use serde_json::Value;

use super::input::SourceSlice;
use super::prompt::{MAX_CITATIONS, MAX_SENTENCE_CHARS, MAX_SENTENCES};

/// Why a sentence was dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropReason {
    /// The entry is not an object with a `text` string and a `citations` list.
    Malformed,
    /// The text is empty once cleaned.
    Empty,
    /// The text is longer than [`MAX_SENTENCE_CHARS`].
    TooLong,
    /// The sentence cites nothing.
    Uncited,
    /// A citation is not a `{file, line}` object, or cites more than
    /// [`MAX_CITATIONS`] places.
    BadCitation,
    /// A citation names a file or line outside the slices the model was shown.
    OutsideSource(Citation),
    /// The answer has more than [`MAX_SENTENCES`] sentences; the rest are cut.
    TooMany,
}

/// One dropped sentence: its place in the answer and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dropped {
    /// Index of the sentence in the agent's answer.
    pub index: usize,
    /// Why it was dropped.
    pub reason: DropReason,
}

/// What survived validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Validated {
    /// The narration, or `None` when no sentence survived (or the answer had
    /// no `sentences` list). A narration with no sentence is discarded.
    pub narration: Option<Narration>,
    /// The sentences that were dropped, in answer order.
    pub dropped: Vec<Dropped>,
}

/// Checks the agent's answer against the slices it was shown.
///
/// A sentence is kept only when its text is non-empty after cleaning and it
/// has at least one citation, and every citation names the file of a slice
/// and a line inside that slice. One bad citation drops its sentence only;
/// the other sentences stay. Kept text is put on one line, with control and
/// bidirectional-override characters removed; it is plain text and is never
/// escaped or rendered.
pub fn validate(output: &Value, sources: &[SourceSlice]) -> Validated {
    let Some(entries) = output.get("sentences").and_then(Value::as_array) else {
        return Validated {
            narration: None,
            dropped: Vec::new(),
        };
    };
    let mut kept = Vec::new();
    let mut dropped = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let result = if kept.len() >= MAX_SENTENCES {
            Err(DropReason::TooMany)
        } else {
            sentence(entry, sources, false)
        };
        match result {
            Ok(s) => kept.push(s),
            Err(reason) => dropped.push(Dropped { index, reason }),
        }
    }
    Validated {
        narration: (!kept.is_empty()).then_some(Narration { sentences: kept }),
        dropped,
    }
}

/// The test for one sentence. With `uncited` a sentence may cite nothing, as
/// in a conversation; a citation it does have must hold either way.
pub(crate) fn sentence(
    entry: &Value,
    sources: &[SourceSlice],
    uncited: bool,
) -> Result<Sentence, DropReason> {
    let text = entry
        .get("text")
        .and_then(Value::as_str)
        .ok_or(DropReason::Malformed)?;
    let raw = entry
        .get("citations")
        .and_then(Value::as_array)
        .ok_or(DropReason::Malformed)?;
    let text = clean_text(text);
    if text.is_empty() {
        return Err(DropReason::Empty);
    }
    if text.chars().count() > MAX_SENTENCE_CHARS {
        return Err(DropReason::TooLong);
    }
    if raw.is_empty() && !uncited {
        return Err(DropReason::Uncited);
    }
    if raw.len() > MAX_CITATIONS {
        return Err(DropReason::BadCitation);
    }
    let mut citations: Vec<Citation> = Vec::with_capacity(raw.len());
    for c in raw {
        let c = citation(c).ok_or(DropReason::BadCitation)?;
        if !sources.iter().any(|s| s.file == c.file && s.covers(c.line)) {
            return Err(DropReason::OutsideSource(c));
        }
        if !citations.contains(&c) {
            citations.push(c);
        }
    }
    Ok(Sentence { text, citations })
}

fn citation(v: &Value) -> Option<Citation> {
    let file = v.get("file")?.as_str()?;
    let file = file.strip_prefix("./").unwrap_or(file).to_owned();
    let line = u32::try_from(v.get("line")?.as_u64()?).ok()?;
    Some(Citation { file, line })
}

/// Characters that are not control characters but can still reorder or
/// hide text: zero-width spaces, directional marks, embeddings, overrides
/// and isolates, invisible operators, tag characters and the byte-order mark.
/// The zero-width joiner and non-joiner stay: several scripts need them.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{200B}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{E0000}'..='\u{E007F}'
    )
}

/// `text` on one line, trimmed, with runs of whitespace made one space and
/// control and invisible characters removed.
pub fn clean_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
    {
        let word: String = word.chars().filter(|c| !is_invisible(*c)).collect();
        if word.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&word);
    }
    out
}

/// [`clean_text`] of `text`, cut to `max` characters.
pub(crate) fn clean_cut(text: &str, max: usize) -> String {
    // Cut before cleaning too, so a pasted essay costs no more than a question.
    let raw: String = text.chars().take(max * 4).collect();
    clean_text(&raw).chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn slices() -> Vec<SourceSlice> {
        vec![
            SourceSlice::new("src/a.rs", 10, "l10\nl11\nl12").unwrap(),
            SourceSlice::new("src/b.rs", 1, "l1").unwrap(),
        ]
    }

    fn cite(file: &str, line: u32) -> Citation {
        Citation {
            file: file.into(),
            line,
        }
    }

    #[test]
    fn one_fabricated_citation_drops_only_its_sentence() {
        let out = json!({"sentences": [
            {"text": "First.", "citations": [{"file": "src/a.rs", "line": 10}]},
            {"text": "Made up.", "citations": [{"file": "src/a.rs", "line": 11}, {"file": "src/a.rs", "line": 99}]},
            {"text": "Third.", "citations": [{"file": "./src/b.rs", "line": 1}]}
        ]});
        let v = validate(&out, &slices());
        let n = v.narration.unwrap();
        let texts: Vec<_> = n.sentences.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["First.", "Third."]);
        assert_eq!(n.sentences[1].citations, [cite("src/b.rs", 1)]);
        assert_eq!(
            v.dropped,
            [Dropped {
                index: 1,
                reason: DropReason::OutsideSource(cite("src/a.rs", 99))
            }]
        );
    }

    #[test]
    fn citations_must_name_a_shown_file_and_line() {
        let check = |c: Value| {
            let out = json!({"sentences": [{"text": "S.", "citations": [c]}]});
            validate(&out, &slices()).narration.is_some()
        };
        assert!(check(json!({"file": "src/a.rs", "line": 12})));
        assert!(!check(json!({"file": "src/a.rs", "line": 9})));
        assert!(!check(json!({"file": "src/a.rs", "line": 13})));
        assert!(!check(json!({"file": "src/b.rs", "line": 2})));
        assert!(!check(json!({"file": "src/c.rs", "line": 1})));
        assert!(!check(json!({"file": "/abs/src/a.rs", "line": 10})));
        assert!(!check(json!({"file": "src/a.rs", "line": "10"})));
        assert!(!check(json!({"file": "src/a.rs", "line": 0})));
        assert!(!check(json!({"file": "src/a.rs", "line": -1})));
        assert!(!check(json!({"file": "src/a.rs", "line": 4294967306u64})));
        assert!(!check(json!({"file": "src/a.rs"})));
        assert!(!check(json!("src/a.rs:10")));
    }

    #[test]
    fn uncited_empty_and_malformed_sentences_are_dropped() {
        let out = json!({"sentences": [
            {"text": "No cite.", "citations": []},
            {"text": "  \n\t ", "citations": [{"file": "src/b.rs", "line": 1}]},
            {"text": 5, "citations": [{"file": "src/b.rs", "line": 1}]},
            {"text": "No list."},
            "just text",
            {"text": "x".repeat(MAX_SENTENCE_CHARS + 1), "citations": [{"file": "src/b.rs", "line": 1}]}
        ]});
        let v = validate(&out, &slices());
        assert_eq!(
            v.narration, None,
            "a narration with no sentence is discarded"
        );
        let reasons: Vec<_> = v.dropped.iter().map(|d| d.reason.clone()).collect();
        assert_eq!(
            reasons,
            [
                DropReason::Uncited,
                DropReason::Empty,
                DropReason::Malformed,
                DropReason::Malformed,
                DropReason::Malformed,
                DropReason::TooLong
            ]
        );
    }

    #[test]
    fn answers_without_a_sentence_list_give_nothing() {
        for out in [json!({}), json!({"sentences": "x"}), json!(null), json!([])] {
            assert_eq!(validate(&out, &slices()).narration, None);
        }
        assert_eq!(
            validate(&json!({"sentences": []}), &slices()).narration,
            None
        );
    }

    #[test]
    fn no_sources_means_nothing_can_be_cited() {
        let out =
            json!({"sentences": [{"text": "S.", "citations": [{"file": "src/a.rs", "line": 10}]}]});
        assert_eq!(validate(&out, &[]).narration, None);
    }

    #[test]
    fn too_many_sentences_are_cut() {
        let s = json!({"text": "S.", "citations": [{"file": "src/b.rs", "line": 1}]});
        let out = json!({"sentences": vec![s; MAX_SENTENCES + 2]});
        let v = validate(&out, &slices());
        assert_eq!(v.narration.unwrap().sentences.len(), MAX_SENTENCES);
        assert_eq!(v.dropped.len(), 2);
        assert!(v.dropped.iter().all(|d| d.reason == DropReason::TooMany));
    }

    #[test]
    fn duplicate_citations_are_merged() {
        let out = json!({"sentences": [{"text": "S.", "citations": [
            {"file": "src/b.rs", "line": 1}, {"file": "./src/b.rs", "line": 1}
        ]}]});
        let n = validate(&out, &slices()).narration.unwrap();
        assert_eq!(n.sentences[0].citations, [cite("src/b.rs", 1)]);
    }

    #[test]
    fn text_is_one_plain_line_and_html_is_left_as_text() {
        assert_eq!(clean_text("  a\n\tb \r\n c  "), "a b c");
        assert_eq!(clean_text("x\u{202E}y\u{200B}z\u{0007}w"), "xyz w");
        assert_eq!(clean_text("<b>bold</b> & co"), "<b>bold</b> & co");
        assert_eq!(clean_text("\u{200B} \u{FEFF}"), "");
        assert_eq!(clean_text("a\u{061C}b\u{E0041}c"), "abc");
        assert_eq!(clean_text("می\u{200C}خواهم"), "می\u{200C}خواهم");
    }
}
