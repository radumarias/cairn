//! Progress export, import and the team view over HTTP, checked against the spec.

mod common;

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::{symlink as symlink_dir, symlink as symlink_file};
// Windows: creating a link needs Developer Mode or an administrator, which
// CI runners have.
#[cfg(windows)]
use std::os::windows::fs::{symlink_dir, symlink_file};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use cairn_core::{Progress, ProgressState, StepId};
use cairn_paths::progress::utc_date;
use cairn_server::{ServeConfig, bind};
use cairn_store::Store;
use common::*;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn post_raw(f: &Fixture, path: &str, body: String) -> (StatusCode, Value) {
    let req = Request::post(format!("/{TOKEN}{path}"))
        .header("host", format!("127.0.0.1:{PORT}"))
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap();
    let res = f.router.clone().oneshot(req).await.unwrap();
    let (parts, body) = res.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    (
        parts.status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn post(f: &Fixture, path: &str, body: &Value) -> (StatusCode, Value) {
    post_raw(f, path, body.to_string()).await
}

/// Every step of every path with the hash it has now, found by reading it.
async fn steps_with_hash(f: &Fixture, n: usize) -> Vec<(String, String)> {
    let (_, v) = get(&f.router, "/api/paths").await;
    let mut ids: Vec<String> = Vec::new();
    for p in v["paths"].as_array().unwrap() {
        for s in p["steps"].as_array().unwrap() {
            let id = s["id"].as_str().unwrap().to_owned();
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    let mut out = Vec::new();
    for id in ids {
        let (_, r) = post(f, "/api/progress", &json!({ "step": id })).await;
        if let Some(h) = r["content_hash"].as_str() {
            out.push((id, h.to_owned()));
            if out.len() == n {
                break;
            }
        }
    }
    // Reading stored them; the tests want an empty store.
    clear(f);
    assert_eq!(out.len(), n, "the fixture has {n} hashed steps");
    out
}

fn clear(f: &Fixture) {
    for ext in ["", "-wal", "-shm"] {
        let _ = fs::remove_file(f.root.join(format!(".cairn/cairn.db{ext}")));
    }
}

fn stored(f: &Fixture) -> Vec<Progress> {
    Store::open(&f.root)
        .unwrap()
        .list_progress("local")
        .unwrap()
}

fn put(f: &Fixture, step: &str, state: ProgressState, hash: Option<&str>) {
    Store::open(&f.root)
        .unwrap()
        .set_progress(&Progress {
            learner: "local".into(),
            step: StepId::from(step),
            state,
            content_hash: hash.map(str::to_owned),
        })
        .unwrap();
}

fn rec(step: &str, state: &str, hash: Option<&str>) -> Value {
    json!({"learner": "local", "step": step, "state": state, "content_hash": hash})
}

fn export_of(records: Vec<Value>) -> Value {
    json!({"schema_version": 1, "learner": "Ana", "exported_on": "2026-12-11", "progress": records})
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn today() -> String {
    utc_date(now_secs())
}

// ---- export ---------------------------------------------------------------

#[tokio::test]
async fn export_is_sorted_hides_wrong_answers_and_stores_nothing() {
    let f = fixture(vec![]);
    let steps = steps_with_hash(&f, 2).await;
    let (a, b) = (&steps[0].0, &steps[1].0);
    put(&f, b, ProgressState::Failed, Some(&steps[1].1));
    put(&f, a, ProgressState::Passed, Some(&steps[0].1));
    put(&f, "/home/ana/secret", ProgressState::Read, None);
    put(&f, "x/file:/Users/ana/y.rs", ProgressState::Read, None);
    // A record that has gone stale since it was stored, but not yet marked.
    put(&f, "gone/step", ProgressState::Read, Some("old"));
    let before = stored(&f);

    let (s, v) = post(
        &f,
        "/api/progress/export",
        &json!({"learner": "Ana", "wrong_answers": false}),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    validate("ProgressExport", &v);
    assert_eq!(v["learner"], "Ana");
    assert_eq!(v["schema_version"], 1);
    let steps_out: Vec<&str> = v["progress"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["step"].as_str().unwrap())
        .collect();
    let mut want = vec![a.as_str(), b.as_str(), "gone/step"];
    want.sort_unstable();
    assert_eq!(steps_out, want, "sorted by step, absolute paths left out");
    let state_of = |id: &str| {
        v["progress"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["step"] == id)
            .unwrap()["state"]
            .clone()
    };
    assert_eq!(state_of(b), "read", "failed is written as read");
    assert_eq!(state_of(a), "passed");
    assert!(
        v["progress"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["learner"] == "local")
    );

    let (_, w) = post(
        &f,
        "/api/progress/export",
        &json!({"learner": "", "wrong_answers": true}),
    )
    .await;
    validate("ProgressExport", &w);
    let kept = w["progress"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["step"] == b.as_str())
        .unwrap()["state"]
        .clone();
    assert_eq!(kept, "failed");
    assert_eq!(stored(&f), before, "the export stores nothing");
}

#[tokio::test]
async fn export_date_is_utc_day_with_no_time() {
    let f = fixture(vec![]);
    let (s, v) = post(
        &f,
        "/api/progress/export",
        &json!({"learner": "Ana", "wrong_answers": false}),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["progress"], json!([]));
    let day = v["exported_on"].as_str().unwrap();
    assert!(day == today() || day == utc_date(now_secs() - 5), "{day}");
    assert_eq!(day.len(), 10);
    assert!(
        day.bytes().all(|b| b.is_ascii_digit() || b == b'-'),
        "no time of day: {day}"
    );
    let (s, v) = post(&f, "/api/progress/export", &json!({"learner": "x"})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    validate("ErrorBody", &v);
}

// ---- import ---------------------------------------------------------------

#[tokio::test]
async fn import_adds_then_changes_nothing_the_second_time() {
    let f = fixture(vec![]);
    let steps = steps_with_hash(&f, 2).await;
    let doc = export_of(vec![
        rec(&steps[0].0, "passed", Some(&steps[0].1)),
        // Arrives stale, but its hash is the hash here: it is read.
        rec(&steps[1].0, "stale", Some(&steps[1].1)),
        rec("no/such/step", "read", None),
    ]);
    let (s, v) = post(&f, "/api/progress/import", &doc).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    validate("ProgressImportResult", &v);
    assert_eq!(
        v,
        json!({"added": 2, "updated": 0, "kept": 0, "unknown": 1})
    );
    let own = stored(&f);
    assert_eq!(own.len(), 2);
    assert!(own.iter().all(|r| r.learner == "local"));
    let by = |id: &str| own.iter().find(|r| r.step.as_str() == id).unwrap().state;
    assert_eq!(by(&steps[0].0), ProgressState::Passed);
    assert_eq!(by(&steps[1].0), ProgressState::Read);
    // The report of the learner shows the same.
    let (_, r) = get(&f.router, "/api/progress").await;
    validate("ProgressReport", &r);

    let (_, v) = post(&f, "/api/progress/import", &doc).await;
    assert_eq!(
        v,
        json!({"added": 0, "updated": 0, "kept": 2, "unknown": 1})
    );
    assert_eq!(stored(&f), own);
}

#[tokio::test]
async fn import_stores_a_changed_hash_as_stale_and_judges_by_hash_not_state() {
    let f = fixture(vec![]);
    let steps = steps_with_hash(&f, 1).await;
    let doc = export_of(vec![rec(&steps[0].0, "passed", Some("not-the-hash-here"))]);
    let (_, v) = post(&f, "/api/progress/import", &doc).await;
    assert_eq!(v["added"], 1);
    assert_eq!(stored(&f)[0].state, ProgressState::Stale);
}

#[tokio::test]
async fn import_rules_through_http() {
    let f = fixture(vec![]);
    let steps = steps_with_hash(&f, 4).await;
    let [(s1, h1), (s2, _), (s3, h3), (s4, _)] = [
        steps[0].clone(),
        steps[1].clone(),
        steps[2].clone(),
        steps[3].clone(),
    ];
    // Rule 3, the case of the issue: a current local record with a hash, a
    // current incoming `passed` record without one. The local record stays.
    put(&f, &s1, ProgressState::Read, Some(&h1));
    // Lead's rule: a hashless record does not clear a stale local record that has a hash.
    put(&f, &s2, ProgressState::Read, Some("old"));
    // Rule 3, hash beats no hash.
    put(&f, &s3, ProgressState::Passed, None);
    // A stale local record with a hash, against a hashless one: stays.
    put(&f, &s4, ProgressState::Stale, Some("old"));
    let doc = export_of(vec![
        rec(&s1, "passed", None),
        rec(&s2, "passed", None),
        rec(&s3, "read", Some(&h3)),
        rec(&s4, "read", None),
    ]);
    let (s, v) = post(&f, "/api/progress/import", &doc).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        v,
        json!({"added": 0, "updated": 1, "kept": 3, "unknown": 0})
    );
    let own = stored(&f);
    let get_rec = |id: &str| own.iter().find(|r| r.step.as_str() == id).unwrap().clone();
    assert_eq!(
        get_rec(&s1).state,
        ProgressState::Read,
        "local with a hash stays"
    );
    assert_eq!(get_rec(&s1).content_hash.as_deref(), Some(h1.as_str()));
    assert_eq!(
        get_rec(&s2).state,
        ProgressState::Stale,
        "stale mark not cleared"
    );
    assert_eq!(get_rec(&s2).content_hash.as_deref(), Some("old"));
    assert_eq!(get_rec(&s3).content_hash.as_deref(), Some(h3.as_str()));
    // The incoming record of s4 has no hash and the local one has: the lead's
    // rule keeps the local stale one.
    assert_eq!(get_rec(&s4).state, ProgressState::Stale);
}

#[tokio::test]
async fn import_refuses_what_is_not_an_export() {
    let f = fixture(vec![]);
    for name in ["future-version", "unknown-state", "missing-hash"] {
        let text = fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/team")
                .join(format!("{name}.json")),
        )
        .unwrap();
        let (s, v) = post_raw(&f, "/api/progress/import", text).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{name}: {v}");
        assert_eq!(v["code"], "invalid_request", "{name}");
        validate("ErrorBody", &v);
    }
    let (s, _) = post_raw(&f, "/api/progress/import", "[]".into()).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(stored(&f).is_empty());
}

fn padded(bytes: usize) -> String {
    let mut records = Vec::new();
    let mut size = 0;
    let mut i = 0;
    while size < bytes {
        let r = rec(&format!("x/{i:08}"), "read", None).to_string();
        size += r.len() + 1;
        records.push(r);
        i += 1;
    }
    format!(
        r#"{{"schema_version":1,"learner":"Ana","exported_on":"2026-12-11","progress":[{}]}}"#,
        records.join(",")
    )
}

#[tokio::test]
async fn import_takes_3_mib_and_refuses_5_mib() {
    let f = fixture(vec![]);
    let body = padded(3 * 1024 * 1024);
    assert!(
        body.len() > 2 * 1024 * 1024,
        "more than axum's default limit"
    );
    let (s, v) = post_raw(&f, "/api/progress/import", body).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(v["unknown"].as_u64().unwrap() > 30_000);
    let (s, v) = post_raw(&f, "/api/progress/import", padded(5 * 1024 * 1024)).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(v["code"], "invalid_request");
}

// ---- team view ------------------------------------------------------------

fn team_dir(f: &Fixture) -> std::path::PathBuf {
    f.root.join(".cairn/team")
}

fn listing(f: &Fixture) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(team_dir(f))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

fn save(f: &Fixture, name: &str, doc: &Value) {
    fs::create_dir_all(team_dir(f)).unwrap();
    fs::write(team_dir(f).join(name), doc.to_string()).unwrap();
}

#[tokio::test]
async fn team_view_has_a_member_for_each_export_and_changes_nothing() {
    let f = fixture(vec![]);
    let steps = steps_with_hash(&f, 2).await;
    put(&f, "mine/step", ProgressState::Read, None);
    let mut ana = export_of(vec![
        rec(&steps[0].0, "read", Some(&steps[0].1)),
        rec(&steps[1].0, "passed", Some("older")),
        rec("no/such/step", "read", None),
    ]);
    ana["learner"] = json!("Ana");
    save(&f, "b-ana.json", &ana);
    let mut bo = export_of(vec![rec(&steps[0].0, "stale", Some(&steps[0].1))]);
    bo["learner"] = json!("Bo");
    save(&f, "a-bo.json", &bo);
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/team/not-an-export.json"),
        team_dir(&f).join("c-notes.json"),
    )
    .unwrap();
    fs::write(team_dir(&f).join("readme.txt"), "not json").unwrap();
    let store_before = stored(&f);

    let (s, v) = get(&f.router, "/api/team").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    validate("TeamView", &v);
    let members = v["members"].as_array().unwrap();
    assert_eq!(members.len(), 2);
    assert_eq!(members[0]["file"], "a-bo.json");
    assert_eq!(members[1]["file"], "b-ana.json");
    assert_eq!(members[1]["learner"], "Ana");
    assert_eq!(members[1]["unknown"], 1);
    let ana_rec = members[1]["report"]["progress"].as_array().unwrap();
    assert!(ana_rec.iter().all(|r| r["learner"] == "Ana"));
    let state = |id: &str| ana_rec.iter().find(|r| r["step"] == id).unwrap()["state"].clone();
    assert_eq!(state(&steps[0].0), "read");
    assert_eq!(state(&steps[1].0), "stale", "judged by hash");
    assert_eq!(
        members[0]["report"]["progress"][0]["state"], "read",
        "arrived stale, same hash here"
    );
    assert!(
        !members[1]["report"]["coverage"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(v["unreadable"].as_array().unwrap().len(), 1);
    assert_eq!(v["unreadable"][0]["file"], "c-notes.json");
    assert_eq!(v["not_read"], 0);
    assert_eq!(v["message"], Value::Null);
    assert_eq!(stored(&f), store_before, "the store is untouched");
    // Only the .gitignore was added; asking again changes nothing.
    let files_before = listing(&f);
    assert_eq!(files_before[0], ".gitignore");
    assert_eq!(files_before.len(), 5);
    get(&f.router, "/api/team").await;
    assert_eq!(listing(&f), files_before);
    assert_eq!(
        fs::read_to_string(team_dir(&f).join("b-ana.json")).unwrap(),
        ana.to_string()
    );
}

#[tokio::test]
async fn team_view_with_no_directory_answers_two_empty_lists() {
    let f = fixture(vec![]);
    assert!(!team_dir(&f).exists());
    let (s, v) = get(&f.router, "/api/team").await;
    assert_eq!(s, StatusCode::OK);
    validate("TeamView", &v);
    assert_eq!(
        v,
        json!({"members": [], "unreadable": [], "not_read": 0, "message": null})
    );
    // It made the directory with its .gitignore.
    assert_eq!(
        fs::read_to_string(team_dir(&f).join(".gitignore")).unwrap(),
        "*\n"
    );
}

#[tokio::test]
async fn gitignore_is_written_once_never_replaced_and_written_again() {
    let f = fixture(vec![]);
    get(&f.router, "/api/team").await;
    // A team's own file stays, byte for byte.
    let own = b"# ours\r\n\xff";
    fs::write(team_dir(&f).join(".gitignore"), own).unwrap();
    get(&f.router, "/api/team").await;
    assert_eq!(fs::read(team_dir(&f).join(".gitignore")).unwrap(), own);
    // The directory was replaced while the server ran.
    fs::remove_dir_all(team_dir(&f)).unwrap();
    fs::create_dir(team_dir(&f)).unwrap();
    get(&f.router, "/api/team").await;
    assert_eq!(
        fs::read_to_string(team_dir(&f).join(".gitignore")).unwrap(),
        "*\n"
    );
}

#[tokio::test]
async fn starting_the_server_writes_the_gitignore_and_git_ignores_later_files() {
    let f = fixture(vec![]);
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(&f.root)
            .output()
    };
    let have_git = git(&["init", "-q"]).is_ok_and(|o| o.status.success());
    let running = bind(
        ServeConfig {
            port: None,
            token: Some(TOKEN.into()),
            dev_proxy: None,
        },
        f.state.clone(),
    )
    .await
    .unwrap();
    drop(running);
    assert_eq!(
        fs::read_to_string(team_dir(&f).join(".gitignore")).unwrap(),
        "*\n"
    );
    save(&f, "ana.json", &export_of(vec![]));
    if have_git {
        let out = git(&["status", "--porcelain", "--untracked-files=all"]).unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(!text.contains(".cairn/team"), "{text}");
        let out = git(&["check-ignore", "-q", ".cairn/team/ana.json"]).unwrap();
        assert!(out.status.success());
    } else {
        eprintln!("git is not installed: the git status check was skipped");
    }
}

#[tokio::test]
async fn team_view_limits_files_size_and_links() {
    let f = fixture(vec![]);
    fs::create_dir_all(team_dir(&f)).unwrap();
    for i in 0..201 {
        fs::write(
            team_dir(&f).join(format!("m{i:03}.json")),
            export_of(vec![]).to_string(),
        )
        .unwrap();
    }
    let (_, v) = get(&f.router, "/api/team").await;
    validate("TeamView", &v);
    assert_eq!(v["members"].as_array().unwrap().len(), 200);
    assert_eq!(v["not_read"], 1);
    assert_eq!(v["members"][199]["file"], "m199.json");
    for i in 0..201 {
        fs::remove_file(team_dir(&f).join(format!("m{i:03}.json"))).unwrap();
    }
    // Over 4 MiB: listed unreadable. A file that is a link is not read.
    fs::write(
        team_dir(&f).join("big.json"),
        vec![b' '; 4 * 1024 * 1024 + 1],
    )
    .unwrap();
    fs::write(team_dir(&f).join("exactly.json"), padded(3 * 1024 * 1024)).unwrap();
    let outside = f.dir.path().join("outside.json");
    fs::write(&outside, export_of(vec![]).to_string()).unwrap();
    symlink_file(&outside, team_dir(&f).join("link.json")).unwrap();
    let (_, v) = get(&f.router, "/api/team").await;
    validate("TeamView", &v);
    let names = |k: &str| -> Vec<String> {
        v[k].as_array()
            .unwrap()
            .iter()
            .map(|m| m["file"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(names("members"), ["exactly.json"]);
    let unreadable = names("unreadable");
    assert!(
        unreadable.contains(&"big.json".to_owned()),
        "{unreadable:?}"
    );
    assert!(
        unreadable.contains(&"link.json".to_owned()),
        "{unreadable:?}"
    );
}

#[tokio::test]
async fn a_link_for_the_team_directory_is_neither_written_nor_read() {
    for link_cairn in [false, true] {
        let f = fixture(vec![]);
        let outside = f.dir.path().join("elsewhere");
        fs::create_dir_all(outside.join("team")).unwrap();
        fs::write(outside.join("team/ana.json"), export_of(vec![]).to_string()).unwrap();
        let target = if link_cairn {
            fs::remove_dir_all(f.root.join(".cairn")).ok();
            symlink_dir(&outside, f.root.join(".cairn")).unwrap();
            outside.join("team")
        } else {
            fs::create_dir_all(f.root.join(".cairn")).unwrap();
            symlink_dir(outside.join("team"), team_dir(&f)).unwrap();
            outside.join("team")
        };
        let running = bind(
            ServeConfig {
                port: None,
                token: Some(TOKEN.into()),
                dev_proxy: None,
            },
            f.state.clone(),
        )
        .await
        .unwrap();
        drop(running);
        let (s, v) = get(&f.router, "/api/team").await;
        assert_eq!(s, StatusCode::OK, "{v}");
        validate("TeamView", &v);
        assert_eq!(v["members"], json!([]));
        assert_eq!(v["unreadable"], json!([]));
        assert!(
            v["message"].as_str().is_some_and(|m| m.contains("link")),
            "{v}"
        );
        assert!(
            !target.join(".gitignore").exists(),
            "wrote through the link"
        );
    }
}

// Unix only: Windows ignores the read-only attribute on a directory.
#[cfg(unix)]
#[tokio::test]
async fn a_directory_that_cannot_be_written_is_still_read() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture(vec![]);
    save(&f, "Ana.JSON", &export_of(vec![]));
    fs::set_permissions(team_dir(&f), fs::Permissions::from_mode(0o555)).unwrap();
    let writable = fs::write(team_dir(&f).join("probe"), "").is_ok();
    let (_, v) = get(&f.router, "/api/team").await;
    fs::set_permissions(team_dir(&f), fs::Permissions::from_mode(0o755)).unwrap();
    if !writable {
        validate("TeamView", &v);
        assert_eq!(v["members"][0]["file"], "Ana.JSON");
        assert_eq!(v["message"], Value::Null);
    }
}
