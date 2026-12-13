//! A snapshot rebuilt from the previous one (`Snapshot::rebuild_system`, as
//! the live refresh does) is the snapshot a full build gives: what the
//! previous build parsed is reused only for files whose bytes did not change.

mod common;
mod multi;

use std::fs;

use cairn_core::NodeId;
use cairn_graph::load::SourceRoots;

#[test]
fn a_rebuild_after_an_edit_equals_a_full_build() {
    let sys = multi::notes();
    let old = sys.state.snapshot();
    let roots = || SourceRoots::system(sys.members.iter().cloned());

    // Nothing changed: the rebuild parses nothing and serves the same.
    let same = old
        .rebuild_system(&sys.home, "notes", roots(), multi::load_merged(&sys))
        .unwrap();
    multi::assert_same(&same, &old);
    assert!(old.files_parsed() > 1);
    assert_eq!(same.files_parsed(), 0);

    // `check_title` in `core` moves down, grows branches and calls a
    // function of its own file; `cli` is untouched.
    let path = sys.root("core").join("src/validate.rs");
    let text = fs::read_to_string(&path).unwrap().replace(
        "    let t = title.trim();\n",
        "    let t = title.trim();\n    \
         if t.len() == 1 || t.len() == 2 && t.is_empty() {\n        \
         return check_title(&t[1..]);\n    }\n    \
         for c in t.chars() {\n        if c == 'a' {\n            continue;\n        }\n        \
         if c == 'b' {\n            break;\n        }\n        \
         while c == 'c' && t.is_empty() {\n            return Ok(());\n        }\n    }\n",
    );
    fs::write(&path, format!("// Moved down.\n\n{text}")).unwrap();

    let rebuilt = same
        .rebuild_system(&sys.home, "notes", roots(), multi::load_merged(&sys))
        .unwrap();
    let full = multi::fresh_build(&sys, "notes", roots());
    multi::assert_same(&rebuilt, &full);
    assert_eq!(rebuilt.files_parsed(), 1, "only core/src/validate.rs");
    assert_eq!(full.files_parsed(), old.files_parsed());

    // The edit is in both: the node moved and its grade rose.
    let id = NodeId::new("core::src_validate_check_title");
    let (before, after) = (old.node(&id).unwrap(), rebuilt.node(&id).unwrap());
    assert_ne!(before.span, after.span);
    assert_ne!(before.complexity, after.complexity);
}
