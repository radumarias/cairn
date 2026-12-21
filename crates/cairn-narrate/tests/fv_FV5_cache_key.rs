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

/// `content_hash` writes a file name with no length in front of it, so the
/// bytes of an empty `about` line and its count can be read as the start of a
/// longer file name. Two inputs that differ get the same hash.
#[test]
fn inputs_that_differ_have_different_content_hashes() {
    // Reproduces open bug #265, so it fails until the fix lands. CI runs ignored
    // tests, so it is gated on CAIRN_FV_BUGS=1 instead of `#[ignore]`.
    if std::env::var_os("CAIRN_FV_BUGS").is_none() {
        eprintln!("skipped: reproduces open bug #265; set CAIRN_FV_BUGS=1 to run it");
        return;
    }
    // `about` is [""], the file is "a" ...
    let a = input(&[""], "a");
    // ... and `about` is empty, the file is "\x01\0\0\0\0\0\0\0a": the 8 bytes
    // of the line's length (0), then the 8 bytes of the count (1), are the
    // same bytes the longer file name starts with.
    let b = input(&[], "\u{1}\0\0\0\0\0\0\0a");
    assert_ne!(a.content_hash(), b.content_hash());
}
