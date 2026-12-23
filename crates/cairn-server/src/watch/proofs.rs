//! Kani proofs of the watcher's pure path functions (FV5, issue #250).
//!
//! Run: `cargo kani -p cairn-server -Z stubbing` (one harness: `--harness NAME`).
//! Compiled only under `cargo kani`; the normal build never sees this file.
//! A proof covers the function as compiled, for the bounded inputs below.
//!
//! | Harness | Rust item (at `ca073a8`) | Bound | Left out |
//! | --- | --- | --- | --- |
//! | `ignored_dir_0..5` | `Filter::relative`, `watch/mod.rs:502`, with `IGNORED_DIRS` (`:44`) | each ignored directory first, or third behind two ordinary ones, with one more segment behind the first; root `/r` | `.gitignore` rules, worktrees and the registry check (stubbed away, they can only turn a path down); a symbolic path (see below) |
//! | `every_ignored_dir_has_a_harness` | `IGNORED_DIRS` | length 6 | |
//! | `relative_never_leaves_the_root` | `Filter::relative`, `:502` | paths `../a`, `a/..` (never accepted) and `a` (comes back as `a`) under `/r` | longer accepted paths, `.` and `worktrees` segments: CBMC did not finish (it ran out of 15 minutes on three two-segment paths) |
//! | `is_remote_len2..4` | `is_remote`, `:665` | every string of 2, 3 or 4 characters over `\`, `/`, `?`, `a` | longer strings; `names_entry` (`:645`), which reads files |
//!
//! Stubs: `Filter::in_worktree` (reads the file system; any answer),
//! `Gitignore::matched_path_or_any_parents` (no rule loaded: no match),
//! `Path::is_dir` (file system) and `core::slice::memchr::memchr` (a naive
//! one; CBMC runs out of memory unrolling `core`'s, which `str::replace` with a
//! `char` pattern calls). The stubs need `-Z stubbing`.
//!
//! Why the path harnesses are not symbolic: `Path::components` over a path of
//! symbolic bytes does not finish (two segments chosen among constants ran
//! past 25 minutes), while a concrete path takes about a minute. The
//! `ignored_dir_*` and `relative_never_leaves_the_root` harnesses therefore
//! enumerate their paths. They are exhaustive for the listed paths, and Kani
//! also checks them for panics and overflow, but they are not a proof over all
//! paths up to a length.
//!
//! Not proved: `replace_path` (`watch/system.rs:313`; private to `system`, and
//! its `str::match_indices` search did not finish even for a one-character
//! text) and `names_entry`.
use crate::watch::*;

/// Naive `memchr`, in place of the word-at-a-time one in `core`. `str::replace`
/// with a `char` pattern calls it, and CBMC runs out of memory unrolling the
/// original. Same contract: the index of the first `x` in `text`.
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

/// `N` bytes drawn from `alphabet`, as a string.
fn any_str<'a, const N: usize>(buf: &'a mut [u8; N], alphabet: &[u8]) -> &'a str {
    for b in buf.iter_mut() {
        let i: usize = kani::any();
        kani::assume(i < alphabet.len());
        *b = alphabet[i];
    }
    std::str::from_utf8(buf).unwrap()
}

/// For every string of `N` characters from `\`, `/`, `?` and `a`, `is_remote`
/// is true exactly when, with `/` read as `\`, it starts with `\\` or `\??\`.
fn is_remote_matches_its_doc<const N: usize>() {
    let mut buf = [0u8; N];
    let s = any_str(&mut buf, br"\/?a");
    let b = s.as_bytes();
    let sep = |i: usize| matches!(b.get(i), Some(b'\\' | b'/'));
    let at = |i: usize, want: u8| b.get(i) == Some(&want);
    let unc = sep(0) && sep(1);
    let nt = sep(0) && at(1, b'?') && at(2, b'?') && sep(3);
    assert_eq!(is_remote(s), unc || nt);
}

/// `is_remote` agrees with its doc comment on every 2-character string.
#[kani::proof]
#[kani::stub(core::slice::memchr::memchr, memchr)]
#[kani::unwind(4)]
fn is_remote_len2() {
    is_remote_matches_its_doc::<2>();
}

/// `is_remote` agrees with its doc comment on every 3-character string.
#[kani::proof]
#[kani::stub(core::slice::memchr::memchr, memchr)]
#[kani::unwind(5)]
fn is_remote_len3() {
    is_remote_matches_its_doc::<3>();
}

/// `is_remote` agrees with its doc comment on every 4-character string.
#[kani::proof]
#[kani::stub(core::slice::memchr::memchr, memchr)]
#[kani::unwind(6)]
fn is_remote_len4() {
    is_remote_matches_its_doc::<4>();
}

// ---------------------------------------------------------------------------
// `Filter::relative`

/// A filter over `/r`, with nothing in the git registry, no `.gitignore`
/// and no worktree known.
fn filter() -> Filter {
    Filter {
        root: PathBuf::from("/r"),
        out_dir: PathBuf::from("/r/graphify-out"),
        gitignore: Gitignore::empty(),
        registry: PathBuf::from("/r/.git/worktrees"),
        worktrees: Mutex::new(Worktrees {
            stamp: None,
            stale: false,
            roots: Vec::new(),
            gone: Vec::new(),
        }),
    }
}

/// `Filter::in_worktree` reads the file system. Any answer will do: it only
/// ever turns a path down.
fn in_worktree(_: &Filter, _: &Path) -> bool {
    kani::any()
}

/// `Gitignore::matched_path_or_any_parents` with no rule loaded: no match.
/// (The real `.gitignore` can only turn more paths down.)
fn no_match<P: AsRef<Path>>(
    _: &Gitignore,
    _: P,
    _: bool,
) -> ignore::Match<&ignore::gitignore::Glob> {
    ignore::Match::None
}

/// `Path::is_dir` reads the file system; its answer only picks how the
/// `.gitignore` rules are matched, and there are none.
fn is_dir(_: &Path) -> bool {
    kani::any()
}

/// `/r/` followed by `segments`, one by one.
fn under_root(segments: &[&str]) -> PathBuf {
    let mut p = PathBuf::from("/r");
    for s in segments {
        p.push(s);
    }
    p
}

/// `IGNORED_DIRS` has the six entries the harnesses below name. Adding one
/// fails this proof until `ignored_dir_harnesses!` lists it too.
#[kani::proof]
fn every_ignored_dir_has_a_harness() {
    assert_eq!(IGNORED_DIRS.len(), 6);
}

/// One harness per entry of `IGNORED_DIRS`, because `Path::components` on a
/// symbolic path is far out of Kani's reach (a path of two segments chosen
/// among constants does not finish in 15 minutes), while on a concrete one it
/// takes seconds. Each harness shows that a path with that directory first
/// or third, one more segment behind it or not, is never accepted.
macro_rules! ignored_dir_harnesses {
    ($($name:ident = $i:literal),*) => {$(
        /// A path with `IGNORED_DIRS[$i]` as its first segment below the root
        /// (followed by a file), or as its third (after two ordinary
        /// directories), is never accepted: `relative` gives `None`.
        #[kani::proof]
        #[kani::stub(Filter::in_worktree, in_worktree)]
        #[kani::stub(Gitignore::matched_path_or_any_parents, no_match)]
        #[kani::stub(Path::is_dir, is_dir)]
        #[kani::unwind(16)]
        fn $name() {
            let d = IGNORED_DIRS[$i];
            let f = filter();
            assert!(f.relative(&under_root(&[d, "a"])).is_none());
            assert!(f.relative(&under_root(&["a", "a", d])).is_none());
        }
    )*};
}

ignored_dir_harnesses!(
    ignored_dir_0 = 0,
    ignored_dir_1 = 1,
    ignored_dir_2 = 2,
    ignored_dir_3 = 3,
    ignored_dir_4 = 4,
    ignored_dir_5 = 5
);

/// `relative` never returns a path that leaves the root: a path with a `..`
/// segment (first or last of two, below the root) is not accepted, and the one
/// path of an ordinary directory that is accepted comes back as that name,
/// with no empty, `.` or `..` segment and no leading `/`.
#[kani::proof]
#[kani::stub(Filter::in_worktree, in_worktree)]
#[kani::stub(Gitignore::matched_path_or_any_parents, no_match)]
#[kani::stub(Path::is_dir, is_dir)]
#[kani::unwind(16)]
fn relative_never_leaves_the_root() {
    let f = filter();
    assert!(f.relative(&under_root(&["..", "a"])).is_none());
    assert!(f.relative(&under_root(&["a", ".."])).is_none());
    if let Some(rel) = f.relative(&under_root(&["a"])) {
        assert_eq!(rel, "a");
    }
}
