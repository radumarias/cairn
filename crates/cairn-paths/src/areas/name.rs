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
    let mut names: Vec<String> = drafts.iter().map(|d| name(tree, d, false)).collect();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for n in &names {
        *seen.entry(n.clone()).or_insert(0) += 1;
    }
    for (d, n) in drafts.iter().zip(names.iter_mut()) {
        if seen[n.as_str()] > 1 {
            *n = name(tree, d, true);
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

/// The largest one or two members, then how many more: `a`, `a and b`,
/// `a, b and 3 more`. `qualified` names members by their full path.
fn name(tree: &Hierarchy, draft: &Draft, qualified: bool) -> String {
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
    let list = match pieces.as_slice() {
        [] => String::from("code"),
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
    };
    let name = match shared_package(tree, draft) {
        Some(package) if !full => format!("{package}: {list}"),
        _ => list,
    };
    name.replace(BANNED, &BANNED.to_lowercase())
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
        if p.level == HierarchyLevel::Repo || p.id.as_str() == ROOT_PACKAGE_ID {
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
        .filter(|i| i.level != HierarchyLevel::Repo && i.id.as_str() != ROOT_PACKAGE_ID)
        .map(|i| i.label.as_str())
        .collect();
    if labels.is_empty() {
        item.label.clone()
    } else {
        labels.join("/")
    }
}
