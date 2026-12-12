//! Plans over a system of repositories: `include` names a repository's
//! generated path as `<repo>/<generator>`.

use cairn_core::{Path, PlanProblemKind};

use super::*;
use crate::generators::system_tests::{NOTES, SystemFixture};

fn compose(fx: &SystemFixture, text: &str) -> (ComposedPlan, Vec<Path>) {
    let plan = parse(text).unwrap();
    let paths = fx.paths();
    let generated: Vec<Path> = paths.into_iter().map(|g| g.path).collect();
    let lookup = |id: &cairn_core::NodeId| fx.enriched.get(id);
    let c = fx.curriculum().with_nodes(&lookup).with_repo(&fx.roots);
    (
        Composer::new(&c, &generated).compose("p.toml", "p", &plan),
        generated,
    )
}

fn plan(entries: &[&str]) -> String {
    let mut s = String::from("format = 1\ntitle = \"T\"\n");
    for e in entries {
        s.push_str(&format!("[[step]]\ninclude = \"{e}\"\n"));
    }
    s
}

fn problems(c: &ComposedPlan) -> Vec<(PlanProblemKind, &str)> {
    c.path
        .problems
        .iter()
        .map(|p| (p.kind, p.message.as_str()))
        .collect()
}

fn step_ids(c: &ComposedPlan) -> Vec<&str> {
    c.path.steps.iter().map(|s| s.id.as_str()).collect()
}

fn path<'p>(paths: &'p [Path], id: &str) -> &'p Path {
    paths.iter().find(|p| p.id.as_str() == id).unwrap()
}

#[test]
fn a_repository_qualified_include_takes_that_repositorys_path() {
    let fx = SystemFixture::notes(&NOTES);
    let (c, paths) = compose(
        &fx,
        &plan(&[
            "orientation",
            "core/core-abstractions",
            "cli/follow-request",
        ]),
    );
    assert!(c.path.problems.is_empty(), "{:?}", problems(&c));
    let mut want: Vec<&str> = Vec::new();
    for id in [
        "orientation",
        "core/core-abstractions",
        "cli/follow-request",
    ] {
        want.extend(path(&paths, id).steps.iter().map(|s| s.id.as_str()));
    }
    assert_eq!(step_ids(&c), want);
}

#[test]
fn a_bare_id_in_more_than_one_repository_is_ambiguous() {
    let fx = SystemFixture::notes(&NOTES);
    let (c, _) = compose(&fx, &plan(&["core-abstractions"]));
    assert!(c.path.steps.is_empty());
    assert_eq!(
        problems(&c),
        [(
            PlanProblemKind::TargetMissing,
            "`core-abstractions` is in more than one repository; name one: \
             `cli/core-abstractions`, `core/core-abstractions`"
        )]
    );
}

#[test]
fn a_repository_that_has_no_such_path_is_missing() {
    let fx = SystemFixture::notes(&NOTES);
    let (c, _) = compose(&fx, &plan(&["nope/orientation"]));
    assert_eq!(
        problems(&c),
        [(
            PlanProblemKind::TargetMissing,
            "there is no Orientation path for this code in `nope`"
        )]
    );
}

#[test]
fn a_deep_dive_is_found_through_its_file_in_a_system() {
    let fx = SystemFixture::notes(&NOTES);
    let text = |inc: &str| {
        format!(
            "format = 1\ntitle = \"T\"\n[[step]]\ninclude = \"{inc}\"\nfile = \"core/src/store.rs\"\n"
        )
    };
    let (bare, paths) = compose(&fx, &text("area-deep-dive"));
    assert!(bare.path.problems.is_empty(), "{:?}", problems(&bare));
    assert_eq!(
        step_ids(&bare),
        path(&paths, "core/area-deep-dive/area:file:core/src/store.rs")
            .steps
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>()
    );
    assert!(bare.remarks.is_empty());
    let (qualified, _) = compose(&fx, &text("core/area-deep-dive"));
    assert_eq!(step_ids(&qualified), step_ids(&bare));
    let (wrong, _) = compose(&fx, &text("cli/area-deep-dive"));
    assert!(wrong.path.steps.is_empty());
    assert_eq!(
        problems(&wrong),
        [(
            PlanProblemKind::TargetMissing,
            "`core/src/store.rs` lies in `core`, not in `cli`"
        )]
    );
}

#[test]
fn a_qualified_include_in_one_repository_is_missing() {
    let fx = crate::plans::tests::Fx::load("rust-notes");
    let plan = fx.compose("t", &plan(&["core/orientation"]));
    assert_eq!(
        problems(&plan),
        [(
            PlanProblemKind::TargetMissing,
            "there is no Orientation path for this code in `core`: this is one repository, not a system"
        )]
    );
}

#[test]
fn the_repository_in_an_include_follows_the_rule_for_a_name() {
    for bad in [
        "Core/orientation",
        "a/b/orientation",
        "/orientation",
        "core/nope",
    ] {
        assert_eq!(
            parse(&plan(&[bad])).unwrap_err().reason,
            Reason::UnknownInclude,
            "{bad}"
        );
    }
}

#[test]
fn a_qualified_deep_dive_in_one_repository_is_missing() {
    let fx = crate::plans::tests::Fx::load("rust-notes");
    let text = "format = 1\ntitle = \"T\"\n[[step]]\ninclude = \"core/area-deep-dive\"\nfile = \"src/store.rs\"\n";
    let plan = fx.compose("t", text);
    assert!(plan.path.steps.is_empty());
    assert_eq!(
        problems(&plan),
        [(
            PlanProblemKind::TargetMissing,
            "`src/store.rs`: this is one repository, not a system"
        )]
    );
}
