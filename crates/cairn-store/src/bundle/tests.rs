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
            skipped: 0,
            invalid: 0,
            unmapped: 0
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
            skipped: 2,
            invalid: 0,
            unmapped: 0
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
            skipped: 0,
            invalid: 3,
            unmapped: 0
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
            skipped: 0,
            invalid: 1,
            unmapped: 0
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

/// A member's bundle in `dir` with these entries.
fn member_bundle(dir: &Path, entries: Vec<Entry>) {
    write_json(
        &dir.join(NARRATIONS_FILE),
        &Narrations {
            format: FORMAT,
            narrations: entries,
        },
    )
    .unwrap();
}

fn entry(kind: &str, id: &str, hash: &str, text: String) -> Entry {
    let k = key(id, hash);
    Entry {
        slot_kind: kind.into(),
        slot_id: id.into(),
        content_hash: hash.into(),
        prompt_version: k.prompt_version,
        provider: k.provider,
        model: k.model,
        level: k.level,
        language: k.language,
        text,
        latest: true,
    }
}

/// `core`'s nodes in the system: graphify's `local_id` to the system id.
fn core_node(local: &str) -> Option<String> {
    ["src_lib", "src_lib_run"]
        .contains(&local)
        .then(|| format!("core::{local}"))
}

const CORE: Member<'static> = Member {
    name: "core",
    node: &core_node,
};

#[test]
fn a_member_bundle_moves_into_the_system() {
    let (m, sys) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let cited = r#"{"sentences":[{"text":"Runs.","citations":[{"file":"src/lib.rs","line":3},{"file":"src/lib.rs","line":4}],"later":1}]}"#;
    member_bundle(
        m.path(),
        vec![
            entry("node", "src_lib_run", "h1", cited.into()),
            // Not a node of the member, and slots whose ids Cairn mints.
            entry("node", "src_gone", "h1", n("gone")),
            entry("area", "area:mod:src", "h1", n("area")),
            entry("step", "s1", "h1", n("step")),
            entry("path_intro", "p1", "h1", n("path")),
        ],
    );
    let dst = Store::open(sys.path()).unwrap();
    let got = import_member(&dst, m.path(), &CORE).unwrap();
    assert_eq!(
        got,
        Imported {
            added: 1,
            skipped: 0,
            invalid: 0,
            unmapped: 4
        }
    );
    let text = dst
        .get_narration(&key("core::src_lib_run", "h1"))
        .unwrap()
        .unwrap();
    let narration: cairn_core::Narration = serde_json::from_str(&text).unwrap();
    let files: Vec<_> = narration.sentences[0]
        .citations
        .iter()
        .map(|c| (c.file.as_str(), c.line))
        .collect();
    assert_eq!(files, [("core/src/lib.rs", 3), ("core/src/lib.rs", 4)]);
    // A field this build does not know is kept.
    assert!(text.contains(r#""later":1"#), "{text}");
    // Nothing is stored under the member's own id.
    assert_eq!(dst.get_narration(&key("src_lib_run", "h1")).unwrap(), None);
    // Changed code: the lesson is the latest of its key, so it shows as stale.
    assert_eq!(
        dst.get_narration(&key("core::src_lib_run", LATEST_MARKER))
            .unwrap()
            .as_deref(),
        Some("h1")
    );
    // A second serve adds nothing.
    let again = import_member(&dst, m.path(), &CORE).unwrap();
    assert_eq!((again.added, again.skipped, again.unmapped), (0, 1, 4));
}

#[test]
fn the_system_bundle_wins_over_a_member_bundle() {
    let (m, sys) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let own = sys.path().join(".cairn/bundle");
    let src = Store::open(sys.path()).unwrap();
    put(&src, "core::src_lib", "h1", "the system's");
    put(&src, "core::src_lib_run", "h2", "the system's newer");
    export(&src, &own, &[sys.path()]).unwrap();
    member_bundle(
        m.path(),
        vec![
            entry("node", "src_lib", "h1", n("the member's")),
            entry("node", "src_lib_run", "h1", n("the member's older")),
        ],
    );
    let other = tempfile::tempdir().unwrap();
    let dst = Store::open(other.path()).unwrap();
    import(&dst, &own).unwrap();
    let got = import_member(&dst, m.path(), &CORE).unwrap();
    assert_eq!((got.added, got.skipped), (1, 1));
    assert_eq!(
        dst.get_narration(&key("core::src_lib", "h1"))
            .unwrap()
            .as_deref(),
        Some(n("the system's").as_str())
    );
    // The member's older lesson is kept, but the system's says what is latest.
    assert!(
        dst.get_narration(&key("core::src_lib_run", "h1"))
            .unwrap()
            .is_some()
    );
    assert_eq!(
        dst.get_narration(&key("core::src_lib_run", LATEST_MARKER))
            .unwrap()
            .as_deref(),
        Some("h2")
    );
}

#[test]
fn a_member_entry_that_is_not_a_plain_narration_is_refused() {
    let (m, sys) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let cite = |file: &str| {
        format!(r#"{{"sentences":[{{"text":"x","citations":[{{"file":{file:?},"line":1}}]}}]}}"#)
    };
    member_bundle(
        m.path(),
        vec![
            entry("node", "src_lib", "a", cite("../cli/src/main.rs")),
            entry("node", "src_lib", "b", cite("/etc/passwd")),
            entry("node", "src_lib", "c", cite(r"src\lib.rs")),
            entry("node", "src_lib", "d", cite("C:/x")),
            entry("node", "src_lib", "e", cite("src//lib.rs")),
            entry("node", "src_lib", "f", "not a narration".into()),
            entry("node", "src_lib", "g", r#"{"sentences":[]}"#.into()),
            entry("bogus", "src_lib", "h", n("x")),
            // serde's array form of a narration: refused, never a panic.
            entry(
                "node",
                "src_lib",
                "i",
                r#"[[["x",[["src/lib.rs",1]]]]]"#.into(),
            ),
            entry(
                "node",
                "src_lib",
                "j",
                r#"{"sentences":[["x",[{"file":"src/lib.rs","line":1}]]]}"#.into(),
            ),
            entry(
                "node",
                "src_lib",
                "k",
                r#"{"sentences":[{"text":"x","citations":[["src/lib.rs",1]]}]}"#.into(),
            ),
        ],
    );
    let dst = Store::open(sys.path()).unwrap();
    let got = import_member(&dst, m.path(), &CORE).unwrap();
    assert_eq!(
        got,
        Imported {
            added: 0,
            skipped: 0,
            invalid: 11,
            unmapped: 0
        }
    );
}

#[test]
fn an_unreadable_member_bundle_is_an_error_and_a_missing_one_is_empty() {
    let (m, sys) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let dst = Store::open(sys.path()).unwrap();
    assert_eq!(
        import_member(&dst, m.path(), &CORE).unwrap(),
        Imported::default()
    );
    std::fs::write(
        m.path().join(NARRATIONS_FILE),
        r#"{"format":2,"narrations":[]}"#,
    )
    .unwrap();
    assert!(matches!(
        import_member(&dst, m.path(), &CORE),
        Err(BundleError::UnsupportedFormat { found: 2, .. })
    ));
    // Over the size limit: refused before it is read (a sparse file).
    std::fs::File::create(m.path().join(NARRATIONS_FILE))
        .unwrap()
        .set_len(MAX_FILE_BYTES + 1)
        .unwrap();
    assert!(matches!(
        import_member(&dst, m.path(), &CORE),
        Err(BundleError::Malformed { .. })
    ));
}

#[test]
fn a_short_root_counts_only_where_a_path_can_start() {
    // A root of two segments counts anywhere, as before.
    let root = Some("/data/app");
    for bad in [
        "see /data/app/src/a.rs",
        "it lives in /data/app.",
        "\"/data/app\"",
        "file:///data/app/x",
        "file://localhost/data/app/x",
        "open vscode://file/data/app/src/main.rs",
        "under.../data/app",
        "/data/app2/x",
        "/data/app-backup/config.toml",
        r"line\n/data/app/src/main.rs",
    ] {
        assert!(looks_private(bad, root), "{bad}");
    }
    // A trailing separator on the root changes nothing.
    assert!(looks_private("at /data/app/x", Some("/data/app/")));
    // A container's `/app`: not inside relative paths or URLs.
    let app = Some("/app");
    for ok in [
        "src/app/main.rs",
        "see web/app/README.md",
        "lib.app/x",
        "my-app/x",
        "src/(auth)/app/login.tsx",
        "routes/[id]/app",
    ] {
        assert!(!looks_private(ok, app), "{ok}");
    }
    for bad in [
        "cd /app && make",
        "(/app/src)",
        "/application",
        r"a\u00a0/app/x",
        r"a\f/app/x",
        r"line\n/app/x",
        // Inside a URL, the root is still the root.
        "open vscode://file/app/src/main.rs:3",
        "file://localhost/app/x",
        "(https://example.dev/app)",
        "under.../app/config",
        "./app/x",
    ] {
        assert!(looks_private(bad, app), "{bad}");
    }
    assert!(!looks_private("/ and /x", Some("/")));
    // A root that holds `\n`, `\t` or `\r` as written, as in a slot id.
    for root in [r"D:\repos\new", r"D:\work\tmp\rel"] {
        assert!(looks_private(&format!("id {root}"), Some(root)), "{root}");
    }
    assert!(!looks_private("Case C: then", Some(r"C:\")));
}
