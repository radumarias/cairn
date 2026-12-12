//! Readable area names from the module paths an area covers.

use std::collections::{HashMap, HashSet};

use cairn_core::{HierarchyId, HierarchyItem, HierarchyLevel};

use super::{Draft, has_code};
use crate::hierarchy::Hierarchy;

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
    let clean = |n: String| n.replace(BANNED, &BANNED.to_lowercase());
    let mut names: Vec<String> = drafts.iter().map(|d| clean(name(tree, d, false))).collect();
    // Equal names: members by their full paths.
    rename_equal(&mut names, drafts, |d, _| clean(name(tree, d, true)));
    // Areas still named after the same directory: it and their largest member.
    rename_equal(&mut names, drafts, |d, n| {
        dir_and_largest(tree, d).map_or_else(|| n.to_owned(), clean)
    });
    unique(names)
}

/// Gives every name that more than one area has the name `rename` makes
/// from the area and its current name.
fn rename_equal(
    names: &mut [String],
    drafts: &[Draft],
    mut rename: impl FnMut(&Draft, &str) -> String,
) {
    let mut seen: HashMap<String, usize> = HashMap::new();
    for n in names.iter() {
        *seen.entry(n.clone()).or_insert(0) += 1;
    }
    for (d, n) in drafts.iter().zip(names.iter_mut()) {
        if seen[n.as_str()] > 1 {
            *n = rename(d, n);
        }
    }
}

/// `dir: largest` for an area of several members named after the directory
/// that holds them (`crates/x: router`); `None` for any other area.
fn dir_and_largest(tree: &Hierarchy, draft: &Draft) -> Option<String> {
    if draft.members.len() < 2 {
        return None;
    }
    let dir = common_dir(tree, &draft.members)?;
    // The largest member with code, before any without; the earliest wins a tie.
    let largest = draft
        .members
        .iter()
        .filter_map(|m| tree.get(m))
        .rev()
        .max_by_key(|m| (has_code(m), tree.size(&m.id)))?;
    Some(format!("{dir}: {}", piece(tree, largest)))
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
/// or package that holds them all (`crates/cairn-paths`, `ui/src/features`),
/// going up past directories whose name says nothing (`src`); when only the
/// repository holds them all, after its largest member (`service`). An area
/// of one member is named after it. `qualified` names members by their full
/// path, to tell equal names apart; a directory's name is already its full
/// path, so [`names`] adds the largest member to it when that is not enough.
fn name(tree: &Hierarchy, draft: &Draft, qualified: bool) -> String {
    if draft.members.len() > 1
        && let Some(dir) = common_dir(tree, &draft.members)
    {
        return dir;
    }
    member_name(tree, draft, qualified)
}

/// The path of the deepest directory or package that holds every member,
/// above any directory whose last segment says nothing (`src`, `lib`); a
/// package is named by its path whatever its last segment. `None` when that
/// is the repository or its root package.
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
    let item = first[at?];
    if tree.is_top(item) {
        return None;
    }
    // In a system ids name the path with the repository's name in front;
    // the area is named by the path inside the repository.
    let prefix = tree.index_of(&item.id).map_or("", |i| tree.prefix_at(i));
    let full = item
        .id
        .as_str()
        .split_once(':')
        .map_or(item.id.as_str(), |(_, p)| p);
    let mut path = match prefix {
        "" => full,
        prefix => full
            .strip_prefix(prefix)
            .and_then(|p| p.strip_prefix('/'))
            .unwrap_or(full),
    };
    if item.level == HierarchyLevel::Package {
        return Some(path.to_owned());
    }
    let package = |path: &str| match prefix {
        "" => HierarchyId::new(format!("pkg:{path}")),
        prefix => HierarchyId::new(format!("pkg:{prefix}/{path}")),
    };
    // Up the path, not the items: a module shown as one item (`server/src`)
    // still has a directory above its last segment (`server`).
    loop {
        let last = path.rsplit('/').next().unwrap_or(path);
        if !GENERIC_DIRS.contains(&last) {
            return Some(path.to_owned());
        }
        path = path.rsplit_once('/')?.0;
        if tree.get(&package(path)).is_some() {
            return Some(path.to_owned());
        }
    }
}

/// The name of an area from its members: the largest one, inside its package
/// when the area is part of one (`crates/x: router`, or `crates/x` for the
/// package's root file). `qualified` names the largest one or two by their
/// full path, then how many more (`a/f.rs, b/f.rs and 1 more`).
fn member_name(tree: &Hierarchy, draft: &Draft, qualified: bool) -> String {
    let mut members: Vec<&HierarchyItem> =
        draft.members.iter().filter_map(|m| tree.get(m)).collect();
    // Members with code first, so a manifest never names an area of code.
    // Stable: equal sizes keep pre-order.
    members.sort_by_key(|m| std::cmp::Reverse((has_code(m), tree.size(&m.id))));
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
/// `lib.rs`, `src/index.ts`, `__init__.py` and the like (a file whose stem
/// says nothing; `main.rs` names itself, so it is not one).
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
        HierarchyLevel::Module => {
            let last = item.label.rsplit('/').next().unwrap_or(&item.label);
            if GENERIC_DIRS.contains(&last) {
                // `src` says nothing; `ui/src` does.
                return named_ancestor(tree, item);
            }
            item.label.clone()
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
            .find(|i| i.level == HierarchyLevel::Package && !tree.is_top(i))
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
        if tree.is_top(p) {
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
        .filter(|i| !tree.is_top(i))
        .map(|i| i.label.as_str())
        .collect();
    if labels.is_empty() {
        item.label.clone()
    } else {
        labels.join("/")
    }
}
