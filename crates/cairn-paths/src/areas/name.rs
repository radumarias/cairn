//! Readable area names from the module paths an area covers.

use std::collections::{HashMap, HashSet};

use cairn_core::{HierarchyId, HierarchyItem, HierarchyLevel};

use super::Draft;
use crate::hierarchy::{Hierarchy, ROOT_PACKAGE_ID};

/// File stems that say nothing about their file; the directory names it.
const GENERIC_STEMS: [&str; 5] = ["mod", "lib", "index", "__init__", "__main__"];

/// Directory names that say nothing about their content.
const GENERIC_DIRS: [&str; 2] = ["src", "lib"];

/// A word graphify uses for its unnamed groups; never part of an area name.
/// Names come from paths, so it can only appear through a directory or file
/// spelled with it; that one letter is lower-cased (`communityEdition`) so a
/// name can never be mistaken for one of graphify's.
const BANNED: &str = "Community";

/// One name per draft, in the same order, all different.
pub(crate) fn names(tree: &Hierarchy, drafts: &[Draft]) -> Vec<String> {
    let name = |d: &Draft, qualified: bool| {
        name(tree, d, qualified).replace(BANNED, &BANNED.to_lowercase())
    };
    let mut names: Vec<String> = drafts.iter().map(|d| name(d, false)).collect();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for n in &names {
        *seen.entry(n.clone()).or_insert(0) += 1;
    }
    for (d, n) in drafts.iter().zip(names.iter_mut()) {
        if seen[n.as_str()] > 1 {
            *n = name(d, true);
        }
    }
    unique(names)
}

/// The names, the first of equal ones kept and the others numbered with the
/// smallest number that makes a name no other area has.
pub(crate) fn unique(names: Vec<String>) -> Vec<String> {
    let originals: HashSet<String> = names.iter().cloned().collect();
    let mut taken: HashSet<String> = HashSet::new();
    let mut out = Vec::with_capacity(names.len());
    for n in names {
        let mut candidate = n.clone();
        let mut k = 1;
        while taken.contains(&candidate) || (k > 1 && originals.contains(&candidate)) {
            k += 1;
            candidate = format!("{n} ({k})");
        }
        taken.insert(candidate.clone());
        out.push(candidate);
    }
    out
}

/// An area's name. An area of several members is named after the directory
/// or package that holds them all (`crates/cairn-paths`, `ui/src`), going up
/// past directories whose name says nothing (`src`); when only the repository
/// holds them all, after its largest member (`service`). An area of one
/// member is named after it. `qualified` names members by their full path,
/// to tell equal names apart; a directory's name is already its full path.
fn name(tree: &Hierarchy, draft: &Draft, qualified: bool) -> String {
    if draft.members.len() > 1
        && let Some(dir) = common_dir(tree, &draft.members)
    {
        return dir;
    }
    member_name(tree, draft, qualified)
}

/// The path of the deepest directory or package that holds every member,
/// above any whose last segment says nothing (`src`, `lib`). `None` when
/// that is the repository or its root package.
fn common_dir(tree: &Hierarchy, members: &[HierarchyId]) -> Option<String> {
    let chains: Vec<Vec<&HierarchyItem>> = members.iter().map(|m| tree.ancestors(m)).collect();
    let first = chains.first()?;
    // The deepest item every chain shares, members themselves excluded.
    let mut at = None;
    for (depth, item) in first.iter().enumerate() {
        let shared = chains
            .iter()
            .all(|c| c.get(depth).is_some_and(|i| i.id == item.id) && c.len() > depth + 1);
        if !shared {
            break;
        }
        at = Some(depth);
    }
    let mut depth = at?;
    loop {
        let item = first[depth];
        if is_top(item) {
            return None;
        }
        let path = item
            .id
            .as_str()
            .split_once(':')
            .map_or(item.id.as_str(), |(_, p)| p);
        let last = path.rsplit('/').next().unwrap_or(path);
        if !GENERIC_DIRS.contains(&last) {
            return Some(path.to_owned());
        }
        depth = depth.checked_sub(1)?;
    }
}

/// Whether an item is the repository or its root package, which name nothing.
fn is_top(item: &HierarchyItem) -> bool {
    item.level == HierarchyLevel::Repo || item.id.as_str() == ROOT_PACKAGE_ID
}

/// The name of an area from its members: the largest one, inside its package
/// when the area is part of one (`crates/x: router`, or `crates/x` for the
/// package's root file). `qualified` names the largest one or two by their
/// full path, then how many more (`a/f.rs, b/f.rs and 1 more`).
fn member_name(tree: &Hierarchy, draft: &Draft, qualified: bool) -> String {
    let mut members: Vec<&HierarchyItem> =
        draft.members.iter().filter_map(|m| tree.get(m)).collect();
    // Stable: equal sizes keep pre-order.
    members.sort_by_key(|m| std::cmp::Reverse(tree.size(&m.id)));
    let mut pieces: Vec<String> = members.iter().map(|m| piece(tree, m)).collect();
    // Two members with the same short name are told apart by their paths.
    let mut distinct = pieces.clone();
    distinct.sort_unstable();
    distinct.dedup();
    let full = qualified || distinct.len() < pieces.len();
    if full {
        pieces = members.iter().map(|m| full_path(tree, m)).collect();
    }
    let list = match (qualified, pieces.as_slice()) {
        (_, []) => String::from("code"),
        // Unqualified, the largest member names the area.
        (false, [a, ..]) | (true, [a]) => a.clone(),
        (true, [a, b]) => format!("{a} and {b}"),
        (true, [a, b, rest @ ..]) => format!("{a}, {b} and {} more", rest.len()),
    };
    match shared_package(tree, draft) {
        // `crates/x/src/lib.rs` in package `crates/x` is the package itself;
        // another path inside it is named from the package down.
        Some(package) if !full => match list.strip_prefix(&format!("{package}/")) {
            Some(rest) if is_root_file(rest) => package,
            Some(rest) => format!("{package}: {rest}"),
            None => format!("{package}: {list}"),
        },
        _ => list,
    }
}

/// Whether a path inside a package is its root file: `src/lib.rs`,
/// `src/main.rs`, `lib.rs`, `index.ts` and the like.
fn is_root_file(path: &str) -> bool {
    let path = path.strip_prefix("src/").unwrap_or(path);
    !path.contains('/') && GENERIC_STEMS.contains(&stem(path))
}

/// The short name of one member.
fn piece(tree: &Hierarchy, item: &HierarchyItem) -> String {
    match item.level {
        HierarchyLevel::File => {
            let stem = stem(&item.label);
            if GENERIC_STEMS.contains(&stem) {
                // `mod.rs` says nothing; `w/mod.rs` does.
                return named_ancestor(tree, item);
            }
            stem.to_owned()
        }
        _ => item.label.clone(),
    }
}

/// The label of the package that holds every member of the area, when the
/// area is only part of it.
fn shared_package(tree: &Hierarchy, draft: &Draft) -> Option<String> {
    // The root package covers everything, so it tells nothing apart.
    let package_of = |m: &HierarchyId| {
        tree.ancestors(m)
            .into_iter()
            .rev()
            .skip(1)
            .find(|i| i.level == HierarchyLevel::Package && i.id.as_str() != ROOT_PACKAGE_ID)
            .map(|i| i.id.clone())
    };
    let first = package_of(draft.members.first()?)?;
    draft
        .members
        .iter()
        .all(|m| package_of(m).as_ref() == Some(&first))
        .then(|| tree.get(&first).map(|p| p.label.clone()))
        .flatten()
}

/// The path of a file down from its nearest ancestor whose name says
/// something (`w/mod.rs`, `src/lib.rs`); the repository, and the root
/// package that stands for it, are left out.
fn named_ancestor(tree: &Hierarchy, item: &HierarchyItem) -> String {
    let mut labels = vec![item.label.as_str()];
    let mut at = tree.parent(&item.id);
    while let Some(p) = at {
        if is_top(p) {
            break;
        }
        labels.push(&p.label);
        let last = p.label.rsplit('/').next().unwrap_or(&p.label);
        if !GENERIC_DIRS.contains(&last) {
            break;
        }
        at = tree.parent(&p.id);
    }
    labels.reverse();
    labels.join("/")
}

/// A file name without its last extension; a dot file stays whole.
fn stem(file: &str) -> &str {
    match file.rfind('.') {
        Some(0) | None => file,
        Some(i) => &file[..i],
    }
}

/// The member's path from the root, labels joined by `/`, the root and the
/// root package (labelled like the repository) left out.
fn full_path(tree: &Hierarchy, item: &HierarchyItem) -> String {
    let chain = tree.ancestors(&item.id);
    let labels: Vec<&str> = chain
        .iter()
        .filter(|i| !is_top(i))
        .map(|i| i.label.as_str())
        .collect();
    if labels.is_empty() {
        item.label.clone()
    } else {
        labels.join("/")
    }
}
