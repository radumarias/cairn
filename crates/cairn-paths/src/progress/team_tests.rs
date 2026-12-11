use cairn_core::{LOCAL_LEARNER, Progress, ProgressState, StepId};

use super::team::{Merged, export, judge, merge, utc_date};

use ProgressState::{Failed, Passed, Read, Stale};

fn rec(step: &str, state: ProgressState, hash: Option<&str>) -> Progress {
    Progress {
        learner: LOCAL_LEARNER.to_owned(),
        step: StepId::from(step),
        state,
        content_hash: hash.map(str::to_owned),
    }
}

#[test]
fn export_sorts_hides_failed_and_leaves_out_absolute_paths() {
    let records = [
        rec("b/2", Failed, Some("h2")),
        rec("a/1", Passed, Some("h1")),
        rec("/home/ana/x", Read, None),
        rec("area-deep-dive/file:/home/ana/x.rs", Read, None),
        rec("c:/x", Read, None),
        rec("a/b//c", Read, None),
        rec("area:mod:src", Stale, Some("h3")),
    ];
    let e = export(&records, "Ana", "2026-12-11", false);
    let steps: Vec<_> = e.progress.iter().map(|r| r.step.as_str()).collect();
    assert_eq!(steps, ["a/1", "a/b//c", "area:mod:src", "b/2"]);
    assert_eq!(e.progress[3].state, Read, "failed is written as read");
    assert_eq!(e.progress[2].state, Stale);
    assert_eq!((e.learner.as_str(), e.schema_version), ("Ana", 1));
    let e = export(&records, "", "2026-12-11", true);
    assert_eq!(e.progress[3].state, Failed);
}

#[test]
fn judging_is_by_hash_alone() {
    // (arrived, own hash, hash now) -> state
    let cases = [
        (Read, Some("a"), Some("a"), Read),
        (Passed, Some("a"), Some("b"), Stale),
        (Stale, Some("a"), Some("a"), Read), // the code is the same here
        (Stale, Some("a"), Some("b"), Stale),
        (Read, None, Some("b"), Read),
        (Passed, Some("a"), None, Passed),
        (Stale, None, Some("b"), Stale), // nothing to compare: mark_stale's rule
        (Failed, None, None, Failed),
    ];
    for (arrived, hash, now, want) in cases {
        let got = judge(&rec("s", arrived, hash), now);
        assert_eq!(got.state, want, "{arrived:?} {hash:?} {now:?}");
        assert_eq!(got.learner, "local");
    }
}

/// Each row: local, incoming (both judged, so Stale means not current), the
/// result, with the rule it checks.
#[test]
fn merge_rules() {
    let h = Some("h");
    #[allow(clippy::type_complexity)]
    let cases: Vec<(&str, Option<Progress>, Progress, Option<Progress>)> = vec![
        // 1: no local record.
        (
            "1 added",
            None,
            rec("s", Passed, h),
            Some(rec("s", Passed, h)),
        ),
        (
            "1 added stale",
            None,
            rec("s", Stale, h),
            Some(rec("s", Stale, h)),
        ),
        // 2: one current, one not.
        (
            "2 incoming current replaces stale local",
            Some(rec("s", Stale, Some("old"))),
            rec("s", Read, h),
            Some(rec("s", Read, h)),
        ),
        (
            "2 current local stays against stale incoming",
            Some(rec("s", Read, h)),
            rec("s", Stale, Some("old")),
            None,
        ),
        // 3: both current.
        (
            "3 hash beats no hash",
            Some(rec("s", Passed, None)),
            rec("s", Read, h),
            Some(rec("s", Read, h)),
        ),
        (
            "3 no hash does not beat hash",
            Some(rec("s", Read, h)),
            rec("s", Passed, None),
            None,
        ),
        (
            "3 passed beats failed",
            Some(rec("s", Failed, h)),
            rec("s", Passed, h),
            Some(rec("s", Passed, h)),
        ),
        (
            "3 failed beats read",
            Some(rec("s", Read, h)),
            rec("s", Failed, h),
            Some(rec("s", Failed, h)),
        ),
        (
            "3 read does not beat passed",
            Some(rec("s", Passed, h)),
            rec("s", Read, h),
            None,
        ),
        (
            "3 equal keeps local",
            Some(rec("s", Read, h)),
            rec("s", Read, h),
            None,
        ),
        (
            "3 neither has a hash: rank decides",
            Some(rec("s", Read, None)),
            rec("s", Passed, None),
            Some(rec("s", Passed, None)),
        ),
        // 4: neither current.
        (
            "4 local stays",
            Some(rec("s", Stale, Some("a"))),
            rec("s", Stale, Some("b")),
            None,
        ),
        // The lead's rule: no hash never replaces a local record with one.
        (
            "lead: hashless current passed does not clear a stale local mark",
            Some(rec("s", Stale, Some("old"))),
            rec("s", Passed, None),
            None,
        ),
        (
            "lead: hashless does not replace a hashed local",
            Some(rec("s", Read, h)),
            rec("s", Passed, None),
            None,
        ),
        (
            "hashless stale local is replaced by a current hashless record",
            Some(rec("s", Stale, None)),
            rec("s", Read, None),
            Some(rec("s", Read, None)),
        ),
    ];
    for (name, local, incoming, want) in cases {
        let got = merge(local.as_ref(), &incoming);
        let want = match (&local, want) {
            (_, None) => Merged::Kept,
            (None, Some(p)) => Merged::Added(p),
            (Some(_), Some(p)) => Merged::Updated(p),
        };
        assert_eq!(got, want, "{name}");
    }
}

#[test]
fn merging_the_result_again_changes_nothing() {
    let h = Some("h");
    let states = [Read, Passed, Failed, Stale];
    for l in states {
        for i in states {
            for (lh, ih) in [(h, h), (None, h), (h, None), (None, None)] {
                let local = rec("s", l, lh);
                let incoming = rec("s", i, ih);
                let after = match merge(Some(&local), &incoming) {
                    Merged::Updated(p) => p,
                    _ => local,
                };
                assert_eq!(merge(Some(&after), &incoming), Merged::Kept);
            }
        }
    }
}

#[test]
fn utc_date_is_a_calendar_day() {
    assert_eq!(utc_date(0), "1970-01-01");
    assert_eq!(utc_date(86_399), "1970-01-01");
    assert_eq!(utc_date(86_400), "1970-01-02");
    assert_eq!(utc_date(951_782_400), "2000-02-29");
    assert_eq!(utc_date(1_798_156_800), "2026-12-25");
    assert_eq!(utc_date(1_796_947_199), "2026-12-10");
    assert_eq!(utc_date(1_796_947_200), "2026-12-11");
    assert_eq!(utc_date(4_107_542_400), "2100-03-01");
}
