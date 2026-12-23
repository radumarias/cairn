//! Reproduces a finding of the Kani work in `narration/proofs.rs` (FV5, #250).

use cairn_core::{NarrationSlot, SlotKind};
use cairn_narrate::narration::{Fallback, SlotInput, SourceSlice};

fn input(about: &[&str], file: &str) -> SlotInput {
    SlotInput {
        slot: NarrationSlot {
            kind: SlotKind::Node,
            id: "n".to_owned(),
        },
        facts: Vec::new(),
        sources: vec![SourceSlice::new(file, 1, "x").unwrap()],
        about: about.iter().map(|s| (*s).to_owned()).collect(),
        fallback: Fallback::default(),
    }
}

/// Without a length in front of the file name, the bytes of an empty `about`
/// line and the count of lines could be read as the start of a longer file
/// name (#265).
#[test]
fn inputs_that_differ_have_different_content_hashes() {
    // `about` is [""], the file is "a" ...
    let a = input(&[""], "a");
    // ... and `about` is empty, the file is "\x01\0\0\0\0\0\0\0a": the 8 bytes
    // of the line's length (0), then the 8 bytes of the count (1), are the
    // same bytes the longer file name starts with.
    let b = input(&[], "\u{1}\0\0\0\0\0\0\0a");
    assert_ne!(a.content_hash(), b.content_hash());
}

/// The same for the number of `about` lines: written after them, as it once
/// was, a reader of the bytes cannot tell it from the length of one more line,
/// and these two inputs fed the hasher the same bytes even with a length in
/// front of each file name.
#[test]
fn the_count_of_about_lines_is_not_read_as_part_of_a_slice() {
    // `text` ends on line 1 << 24, whose low three bytes are zero, so that the
    // file "a" and the numbers after it spell a name length of 353.
    let tail = "\n".repeat((1 << 24) - 1) + "x";
    let len = |n: usize| String::from_utf8((n as u64).to_le_bytes().to_vec()).unwrap();
    let number = |n: u32| String::from_utf8(n.to_le_bytes().to_vec()).unwrap();
    let pad = "b".repeat(344);
    // The second input's first line, last line, text length and text, all
    // inside the first input's text.
    let inner = number(1) + &number(1 << 24) + &len(tail.len()) + &tail;
    let text = pad.clone() + &inner;
    let file = format!("\u{1}{}{pad}", len(text.len()));
    assert_eq!(file.len(), 353);
    let with = |about: &[&str], file: &str, text: &str| SlotInput {
        sources: vec![SourceSlice::new(file, 1, text).unwrap()],
        ..input(about, file)
    };
    let a = with(&[], "a", &text);
    let b = with(&[""], &file, &tail);
    assert_eq!(a.sources[0].span.end, 1 << 24);
    assert_ne!(a.content_hash(), b.content_hash());
}

/// Without a length in front of the file name, one long name could spell the
/// rest of a slice and the name of the next one, so one slice and two fed the
/// hasher the same bytes.
#[test]
fn a_file_name_does_not_read_as_two_slices() {
    let with = |files: &[&str]| SlotInput {
        sources: files
            .iter()
            .map(|f| SourceSlice::new(*f, 1, "x").unwrap())
            .collect(),
        ..input(&[], "a")
    };
    // "a", then line 1 to line 1, one byte of text, "x", the 0 byte, then "b".
    let long = "a\u{1}\0\0\0\u{1}\0\0\0\u{1}\0\0\0\0\0\0\0x\0b";
    assert_ne!(
        with(&["a", "b"]).content_hash(),
        with(&[long]).content_hash()
    );
}
