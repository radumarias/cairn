//! Kani proofs of the narration cache key (FV5, issue #250).
//!
//! Run: `cargo kani -p cairn-narrate -Z stubbing` (one harness: `--harness NAME`).
//! Compiled only under `cargo kani`; the normal build never sees this file.
//!
//! | Model | Rust item | Left out |
//! | --- | --- | --- |
//! | the bytes fed to the hasher | `SlotInput::content_hash`, `input.rs` | BLAKE3 itself (`update` records, `finalize` is constant), and the 16-byte hex of its output |
//! | the key | `Narrator::key`, `narration/mod.rs`, rebuilt as a literal in `key_of` | the other fields (`prompt_version`, provider, model, level, language) are the same constants for both inputs; `Narrator` itself holds a `HashMap`, which CBMC does not finish building |
//! | `SlotInput` fields | `slot`, `about`, `sources` (file, span, text) | `facts` and `fallback` (documented as not hashed); `SourceSlice::repo` (private) |
//!
//! "Different inputs, different keys" is proved up to a hash collision: the
//! harnesses show the key differs in its slot or in the bytes its content hash
//! is computed from. The harnesses cover only the shapes below. For all inputs
//! it rests on an argument, not a proof: the number of `about` lines comes
//! first, every string has its length before it and every number a fixed
//! width, so the bytes can be read back in one way only (issue #265;
//! `tests/fv_FV5_cache_key.rs` holds two collisions of the earlier layouts).
//!
//! Shapes proved (every byte is any of `a`, `b`, `\x01`, `\0`): one `about`
//! line of one byte against another; none against one empty line; one line of
//! two bytes against two of one; no slice against a slice of a one-byte file
//! and a one-byte text; no line and a nine-byte file against an empty line and
//! a one-byte file, which fed the same bytes before #265 was fixed. Slices with both a symbolic file and text, and
//! several slices, ran out of memory (see PR).
use std::sync::Mutex;

use cairn_core::{NarrationSlot, SlotKind};

use crate::narration::*;

/// The bytes `content_hash` has fed to the hasher so far.
static FED: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// `blake3::Hasher::new`, without its look at the processor's features, which
/// Kani cannot compile. Nothing reads the value: `update` and `finalize` below
/// are stubs.
#[allow(unsafe_code)]
fn new() -> blake3::Hasher {
    // SAFETY: the stubs never read the hasher, and it is dropped without
    // running anything (a `Hasher` owns no heap memory). Only under `cargo kani`.
    unsafe { std::mem::MaybeUninit::<blake3::Hasher>::zeroed().assume_init() }
}

/// `blake3::Hasher::update`, recording what it is given instead of hashing
/// it. BLAKE3 over symbolic bytes is far out of Kani's reach, so the proofs
/// are about the bytes the key feeds to it, and a hash collision is the one
/// way two inputs can still share a key (the premise any content hash needs).
fn update<'a>(h: &'a mut blake3::Hasher, input: &[u8]) -> &'a mut blake3::Hasher {
    FED.lock().unwrap().extend_from_slice(input);
    h
}

/// `blake3::Hasher::finalize`, a constant: the proofs read `FED`.
fn finalize(_: &blake3::Hasher) -> blake3::Hash {
    blake3::Hash::from_bytes([0; 32])
}

/// Naive `memchr`, in place of the word-at-a-time one in `core`, which CBMC
/// runs out of memory unrolling. `SourceSlice::new` counts lines with it.
fn memchr(x: u8, text: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < text.len() {
        if text[i] == x {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// `format!`, which `content_hash` uses to spell its result in hex. The proofs
/// read the bytes fed to the hasher, not the text built from its output, and
/// formatting is slow for CBMC.
fn format(_: std::fmt::Arguments<'_>) -> String {
    String::new()
}

/// A string of exactly `n` bytes drawn from `a`, `b` and the control bytes
/// `\x01` and `\0`, so that bytes of the fixed-width fields can be spelled.
/// The length is fixed because CBMC runs out of memory on a symbolic one.
fn any_string(n: usize) -> String {
    const ALPHABET: [u8; 4] = [b'a', b'b', 1, 0];
    let mut bytes = Vec::new();
    for _ in 0..n {
        let i: usize = kani::any();
        kani::assume(i < ALPHABET.len());
        bytes.push(ALPHABET[i]);
    }
    String::from_utf8(bytes).unwrap()
}

/// The shape of an input: the length of each `about` line, and for a slice
/// the length of its file name and of its text.
#[derive(Clone, Copy)]
struct Shape {
    about: &'static [usize],
    slice: Option<(usize, usize)>,
    /// Which part of the slice is symbolic; the other is fixed at `a`s. CBMC
    /// does not finish with both symbolic.
    vary: Vary,
}

#[derive(Clone, Copy)]
enum Vary {
    File,
    Text,
}

/// An input of shape `shape` and any contents, of any slot. The facts and the
/// fallback, which the key does not read, stay empty.
fn any_input(shape: Shape) -> SlotInput {
    let kind = match kani::any::<u8>() % 4 {
        0 => SlotKind::Node,
        1 => SlotKind::Step,
        2 => SlotKind::Area,
        _ => SlotKind::PathIntro,
    };
    let about = shape.about.iter().map(|&n| any_string(n)).collect();
    let mut sources = Vec::new();
    if let Some((file, text)) = shape.slice {
        let start: u32 = kani::any();
        kani::assume(start >= 1 && start <= 2);
        let (file, text) = match shape.vary {
            Vary::File => (any_string(file), "a".repeat(text)),
            Vary::Text => ("a".repeat(file), any_string(text)),
        };
        sources.push(SourceSlice::new(file, start, text).unwrap());
    }
    SlotInput {
        slot: NarrationSlot {
            kind,
            id: any_string(1),
        },
        facts: Vec::new(),
        sources,
        about,
        fallback: Fallback::default(),
    }
}

/// The key of `input` as `Narrator::key` builds it, and the bytes its content
/// hash was computed from. (`Narrator::key` itself is out of reach: a
/// `Narrator` holds a `HashMap`, and building one is more than CBMC finishes
/// in ten minutes. Its body is this literal, the fields from the options.)
fn key_of(input: &SlotInput) -> (CacheKey, Vec<u8>) {
    FED.lock().unwrap().clear();
    let key = CacheKey {
        slot: input.slot.clone(),
        content_hash: input.content_hash(),
        prompt_version: PROMPT_VERSION.to_owned(),
        provider: "p".to_owned(),
        model: DEFAULT_MODEL.to_owned(),
        level: ReaderLevel::Beginner,
        language: "en".to_owned(),
    };
    (key, std::mem::take(&mut *FED.lock().unwrap()))
}

/// Two inputs that agree in their slot, `about` lines and slices get equal
/// keys; two that differ in one of those get keys that differ, in the slot or
/// in the bytes the content hash is computed from.
fn tells_apart(a: Shape, b: Shape) {
    let (a, b) = (any_input(a), any_input(b));
    let (ka, fa) = key_of(&a);
    let (kb, fb) = key_of(&b);
    let same = a.slot == b.slot && a.about == b.about && a.sources == b.sources;
    if same {
        assert!(ka == kb && fa == fb);
    } else {
        assert!(ka.slot != kb.slot || fa != fb);
    }
}

macro_rules! tells_apart_harnesses {
    ($($name:ident($unwind:literal): $doc:literal, $a:expr, $b:expr;)*) => {$(
        #[doc = $doc]
        #[kani::proof]
        #[kani::stub(blake3::Hasher::new, new)]
        #[kani::stub(blake3::Hasher::update, update)]
        #[kani::stub(blake3::Hasher::finalize, finalize)]
        #[kani::stub(std::fmt::format, format)]
        #[kani::stub(core::slice::memchr::memchr, memchr)]
        #[kani::unwind($unwind)]
        fn $name() {
            tells_apart($a, $b);
        }
    )*};
}

const NONE: Shape = Shape {
    about: &[],
    slice: None,
    vary: Vary::File,
};

tells_apart_harnesses! {
    key_one_about_line_vs_one(18):
        "Two inputs with one `about` line of one byte each get keys that differ unless slot and line agree.",
        Shape { about: &[1], ..NONE }, Shape { about: &[1], ..NONE };
    key_no_about_line_vs_one(18):
        "An input with no `about` line and one with one empty line get different keys.",
        NONE, Shape { about: &[0], ..NONE };
    key_about_line_split(18):
        "One `about` line of two bytes and two of one byte each get different keys.",
        Shape { about: &[2], ..NONE }, Shape { about: &[1, 1], ..NONE };
    key_no_slice_vs_one(30):
        "An input with no slice and one with a slice get different keys.",
        NONE, Shape { slice: Some((1, 1)), ..NONE };
    key_empty_about_line_vs_longer_file_name(46):
        "A longer file name cannot spell an empty `about` line and the count of lines.",
        Shape { slice: Some((9, 1)), ..NONE }, Shape { about: &[0], slice: Some((1, 1)), ..NONE };
}
