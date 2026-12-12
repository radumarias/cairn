use cairn_core::{NarrationSlot, SlotKind};

use super::*;
use crate::NarrationKey;

fn key(id: &str, hash: &str) -> NarrationKey {
    NarrationKey {
        slot: NarrationSlot {
            kind: SlotKind::Node,
            id: id.into(),
        },
        content_hash: hash.into(),
        prompt_version: "p1".into(),
        provider: "claude-code".into(),
        model: "default".into(),
        level: "intermediate".into(),
        language: "en".into(),
    }
}

/// A narration's stored JSON.
fn n(text: &str) -> String {
    format!(r#"{{"sentences":[{{"text":{text:?},"citations":[{{"file":"a.rs","line":1}}]}}]}}"#)
}

/// Puts a narration and the latest marker the way the narration cache does.
fn put(s: &Store, id: &str, hash: &str, text: &str) {
    s.put_narration(&key(id, hash), &n(text)).unwrap();
    s.put_narration(&key(id, LATEST_MARKER), hash).unwrap();
}

#[test]
fn round_trip_keeps_hash_and_marks_changed_code_stale() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let dir = a.path().join(".cairn/bundle");
    let src = Store::open(a.path()).unwrap();
    put(&src, "n1", "h1", "one");
    put(&src, "n2", "h2", "two");
    let out = export(&src, &dir, &[a.path()]).unwrap();
    assert_eq!(
        out,
        Exported {
            narrations: 2,
            skipped: 0
        }
    );

    let dst = Store::open(b.path()).unwrap();
    let got = import(&dst, &dir).unwrap();
    assert_eq!(
        got,
        Imported {
            added: 2,
            skipped: 0
        }
    );
    assert_eq!(
        dst.get_narration(&key("n1", "h1")).unwrap().as_deref(),
        Some(n("one").as_str())
    );
    // Changed code: no entry for the new hash, but the old one is the latest.
    assert_eq!(dst.get_narration(&key("n1", "h9")).unwrap(), None);
    assert_eq!(
        dst.get_narration(&key("n1", LATEST_MARKER))
            .unwrap()
            .as_deref(),
        Some("h1")
    );
    // Importing twice adds nothing.
    assert_eq!(
        import(&dst, &dir).unwrap(),
        Imported {
            added: 0,
            skipped: 2
        }
    );
}

#[test]
fn markers_and_old_hashes_are_not_exported() {
    let a = tempfile::tempdir().unwrap();
    let s = Store::open(a.path()).unwrap();
    put(&s, "n1", "old", "old text");
    put(&s, "n1", "new", "new text");
    export(&s, a.path(), &[]).unwrap();
    let f: Narrations =
        serde_json::from_slice(&std::fs::read(a.path().join(NARRATIONS_FILE)).unwrap()).unwrap();
    assert_eq!(f.format, FORMAT);
    assert_eq!(f.narrations.len(), 2);
    let new = f
        .narrations
        .iter()
        .find(|e| e.content_hash == "new")
        .unwrap();
    assert!(new.latest);
    assert!(f.narrations.iter().all(|e| e.content_hash != LATEST_MARKER));
}

#[test]
fn local_marker_wins_over_the_bundle() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let src = Store::open(a.path()).unwrap();
    put(&src, "n1", "h1", "one");
    export(&src, a.path(), &[]).unwrap();
    let dst = Store::open(b.path()).unwrap();
    put(&dst, "n1", "h2", "local newer");
    import(&dst, a.path()).unwrap();
    assert_eq!(
        dst.get_narration(&key("n1", LATEST_MARKER))
            .unwrap()
            .as_deref(),
        Some("h2")
    );
}

#[test]
fn entries_with_paths_or_emails_are_skipped() {
    let a = tempfile::tempdir().unwrap();
    let s = Store::open(a.path()).unwrap();
    put(&s, "ok", "h", "reads src/config.rs and http://x.dev/a");
    put(&s, "home", "h", "see /home/ana/work/app/src/a.rs");
    put(&s, "mac", "h", "in /Users/ana/app");
    put(&s, "win", "h", r"C:\Users\ana\app");
    put(&s, "root", "h", &format!("in {}", a.path().display()));
    put(&s, "mail", "h", "ask ana@example.com");
    let out = export(&s, a.path(), &[a.path()]).unwrap();
    assert_eq!(
        out,
        Exported {
            narrations: 1,
            skipped: 5
        }
    );
    let text = std::fs::read_to_string(a.path().join(NARRATIONS_FILE)).unwrap();
    assert!(!text.contains("/home/") && !text.contains("example.com"));
}

#[test]
fn unreadable_bundles_are_errors_and_missing_is_empty() {
    let a = tempfile::tempdir().unwrap();
    let s = Store::open(a.path()).unwrap();
    assert_eq!(import(&s, a.path()).unwrap(), Imported::default());
    std::fs::write(
        a.path().join(NARRATIONS_FILE),
        r#"{"format":2,"narrations":[]}"#,
    )
    .unwrap();
    assert!(matches!(
        import(&s, a.path()),
        Err(BundleError::UnsupportedFormat { found: 2, .. })
    ));
    std::fs::write(a.path().join(NARRATIONS_FILE), "nope").unwrap();
    assert!(matches!(
        import(&s, a.path()),
        Err(BundleError::Malformed { .. })
    ));
}

#[test]
fn hostile_entries_are_skipped() {
    let a = tempfile::tempdir().unwrap();
    let s = Store::open(a.path()).unwrap();
    let mk = |kind: &str, hash: &str| Entry {
        slot_kind: kind.into(),
        slot_id: "n".into(),
        content_hash: hash.into(),
        prompt_version: "p".into(),
        provider: "x".into(),
        model: "m".into(),
        level: "l".into(),
        language: "en".into(),
        text: "t".into(),
        latest: false,
    };
    write_json(
        &a.path().join(NARRATIONS_FILE),
        &Narrations {
            format: FORMAT,
            narrations: vec![mk("bogus", "h"), mk("node", LATEST_MARKER), mk("node", "")],
        },
    )
    .unwrap();
    assert_eq!(
        import(&s, a.path()).unwrap(),
        Imported {
            added: 0,
            skipped: 3
        }
    );
}

#[test]
fn area_names_round_trip() {
    let a = tempfile::tempdir().unwrap();
    let n = write_areas(
        a.path(),
        &[("b".into(), "Beta".into()), ("a".into(), "Alpha".into())],
    )
    .unwrap();
    assert_eq!(n, 2);
    let got = read_areas(a.path()).unwrap();
    assert_eq!(got[0].id, "a");
    assert_eq!(got[1].name, "Beta");
    assert!(read_areas(&a.path().join("none")).unwrap().is_empty());
}

#[test]
fn privacy_filter_catches_leaks_and_spares_lookalikes() {
    for bad in [
        "Report problems to ana@example.com.",
        "see /home/ana/app",
        "at \"/Users/ana/app\"",
        r"C:\\Users\\ana",
        r"\\\\build01\\share",
        "line one\\n/home/ana/x",
    ] {
        assert!(looks_private(bad, None), "{bad}");
    }
    for ok in [
        "src/pages/home/index.tsx",
        "api/Users/UserController.cs and ./var/x",
        "pinned to react@18.2.0",
        "line\\n@app.route",
        "Case A:\\n then B",
        "http://localhost:3000/a",
    ] {
        assert!(!looks_private(ok, None), "{ok}");
    }
}

#[test]
fn a_marker_pointing_at_a_pruned_narration_moves_to_the_import() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let src = Store::open(a.path()).unwrap();
    put(&src, "n1", "h2", "two");
    export(&src, a.path(), &[]).unwrap();
    let dst = Store::open(b.path()).unwrap();
    put(&dst, "n1", "h1", "one");
    dst.delete_narration(&key("n1", "h1")).unwrap();
    import(&dst, a.path()).unwrap();
    assert_eq!(
        dst.get_narration(&key("n1", LATEST_MARKER))
            .unwrap()
            .as_deref(),
        Some("h2")
    );
}

#[test]
fn text_that_is_not_a_narration_is_not_imported() {
    let a = tempfile::tempdir().unwrap();
    let s = Store::open(a.path()).unwrap();
    s.put_narration(&key("n1", "h"), "just prose").unwrap();
    export(&s, a.path(), &[]).unwrap();
    let b = tempfile::tempdir().unwrap();
    let dst = Store::open(b.path()).unwrap();
    assert_eq!(
        import(&dst, a.path()).unwrap(),
        Imported {
            added: 0,
            skipped: 1
        }
    );
}

#[test]
fn bake_after_pulling_newer_lessons_keeps_both() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let src = Store::open(a.path()).unwrap();
    put(&src, "n1", "h_new", "new");
    export(&src, a.path(), &[]).unwrap();
    // Another cache has older code narrated, imports the bundle, then bakes.
    let dst = Store::open(b.path()).unwrap();
    put(&dst, "n1", "h_old", "old");
    import(&dst, a.path()).unwrap();
    export(&dst, b.path(), &[]).unwrap();
    let f: Narrations =
        serde_json::from_slice(&std::fs::read(b.path().join(NARRATIONS_FILE)).unwrap()).unwrap();
    let hashes: Vec<_> = f
        .narrations
        .iter()
        .map(|e| e.content_hash.as_str())
        .collect();
    assert!(
        hashes.contains(&"h_new") && hashes.contains(&"h_old"),
        "{hashes:?}"
    );
}

#[test]
fn several_roots_are_refused_before_the_newest_per_key_are_kept() {
    let a = tempfile::tempdir().unwrap();
    let s = Store::open(a.path()).unwrap();
    // Not under a prefix `looks_private` knows: only the roots name it.
    let (first, second) = (Path::new("/data/one"), Path::new("/data/two"));
    // The newest narration of the slot names the second root; the older one is valid.
    s.put_narration(&key("n1", "old"), &n("reads src/a.rs"))
        .unwrap();
    put(&s, "n1", "new", "in /data/two/src/a.rs");
    let out = export(&s, a.path(), &[first, second]).unwrap();
    assert_eq!(
        out,
        Exported {
            narrations: 1,
            skipped: 1
        }
    );
    let file: Narrations =
        serde_json::from_slice(&std::fs::read(a.path().join(NARRATIONS_FILE)).unwrap()).unwrap();
    assert_eq!(file.narrations.len(), 1);
    assert_eq!(file.narrations[0].content_hash, "old");

    // With only the first root the second is not known to be private.
    let out = export(&s, a.path(), &[first]).unwrap();
    assert_eq!(out.skipped, 0);
}
