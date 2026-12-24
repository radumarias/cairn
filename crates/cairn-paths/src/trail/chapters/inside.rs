//! Inside an area: its files, what others lean on first.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use cairn_core::trail::{Anchor, Chapter, StageKind, StopQuestion};
use cairn_core::{NodeCategory, NodeKind, Path};

use super::{Maker, chapter as blank_chapter, chapter_id, minutes, repo_of, stop};
use crate::trail::index::Index;
use crate::trail::questions::more_by_the_code;
use crate::trail::words::{capital, code, count, kind, list, slug};

/// How many of a file's symbols a stop names.
const MOST_NAMED: usize = 3;

/// The chapter with the name of the area. `None` when there are not two files
/// to put in an order.
pub(super) fn chapter(m: &mut Maker<'_>, path: &Path) -> Option<(String, Chapter)> {
    let repo = repo_of(path);
    let title = path
        .title
        .strip_prefix("Deep dive: ")
        .unwrap_or(&path.title);
    let title = title.strip_prefix("crates/").unwrap_or(title);
    let name = match repo {
        Some(repo) => title.strip_suffix(&format!(" ({repo})")).unwrap_or(title),
        None => title,
    };
    let index = m.index;
    let mut files: Vec<usize> = Vec::new();
    for step in &path.steps {
        let file = step.source.as_ref().and_then(|s| index.find_file(&s.file));
        if let Some(f) = file
            && !files.contains(&f)
            && index.file(f).lines > 0
            && !(m.aside && index.file(f).category == NodeCategory::Config)
        {
            files.push(f);
        }
    }
    if files.len() < 2 {
        return None;
    }
    let id = m
        .chapter_ids
        .take(chapter_id(&slug(name).to_lowercase(), path));
    let mut stops = Vec::new();
    for (i, &f) in files.iter().enumerate() {
        let file = index.file(f);
        let stop_id = m.ids.take(format!("{id}-{}", slug(&file.path)));
        let defined = |s: &usize| {
            matches!(
                index.symbol(*s).kind,
                NodeKind::Struct
                    | NodeKind::Enum
                    | NodeKind::Trait
                    | NodeKind::Function
                    | NodeKind::Type
            ) && !index.is_test(*s)
                && index.is_named(*s)
        };
        let mut named: Vec<usize> = index.symbols_of(f).filter(defined).collect();
        named.sort_by_key(|&s| Reverse(index.into(s).len()));
        named.truncate(MOST_NAMED);

        let short_name = index.file_code(f);
        let lines = count(file.lines as usize, "line");
        let names: Vec<String> = named
            .iter()
            .zip(1..)
            .map(|(&s, n)| format!("{} {{{n}}}", code(&index.name(s))))
            .collect();
        let used = named.iter().any(|&s| !index.into(s).is_empty());
        let by_others = if named.iter().all(|&s| index.is_used_outside(s)) {
            "that others use"
        } else {
            "used"
        };
        let first = match (names.as_slice(), used) {
            ([], _) => format!("{short_name} has {lines} {{1}}."),
            ([one], true) => {
                format!("{short_name} has {lines}. The part {by_others} most is {one}.")
            }
            (names, true) => format!(
                "{short_name} has {lines}. The parts {by_others} most are {}.",
                list(names)
            ),
            (names, false) => format!("{short_name} has {lines}. It defines {}.", list(names)),
        };
        let users = Index::by_count(index.used_by(f));
        let others = capital(&count(users.len(), "other file"));
        let mut second = match users.as_slice() {
            [] if index.seems_used(f) => "The graph has no link to it from another file".to_owned(),
            [] => "No other file uses it".to_owned(),
            [only] => format!("{others} uses it, namely {}", index.file_code(only.file)),
            [most, ..] => {
                format!(
                    "{others} use it, first of all {}",
                    index.file_code(most.file)
                )
            }
        };
        match index.uses(f).len() {
            0 => second.push('.'),
            n => second.push_str(&format!(". It leans on {} itself.", count(n, "file"))),
        }
        let missed = index.missed(index.used_by(f), &index.shared_types(f));
        if !missed.is_empty() {
            second.push_str(&more_by_the_code(missed.len()));
        }

        let parts: Vec<Anchor> = if named.is_empty() {
            vec![index.at_file(f, "the whole file")]
        } else {
            let what = |s: usize| kind(index.symbol(s).kind, &file.path);
            named.iter().map(|&s| index.at_symbol(s, what(s))).collect()
        };
        let mut stop = stop(stop_id, short_name, parts);
        if !named.is_empty() {
            stop.around = Some(Anchor {
                span: None,
                note: None,
                ..index.at_file(f, "")
            });
        }
        stop.short = file
            .summary
            .clone()
            .unwrap_or_else(|| match file.symbols.len() {
                0 => format!("{}, and nothing defined in them.", capital(&lines)),
                n => format!("{} in {lines}.", capital(&count(n, "named thing"))),
            });
        stop.body = vec![first, second];
        stop.question = question(index, f, &named, &missed, i, &stop.id);
        stop.minutes = minutes(&stop);
        stops.push(stop);
    }
    let within = match repo {
        Some(repo) => format!("Inside {name} in {repo}"),
        None => format!("Inside {name}"),
    };
    let mut chapter = blank_chapter(
        id,
        within,
        format!(
            "Read the files of {} in an order that makes sense: what others lean on comes first.",
            code(name)
        ),
        StageKind::Near,
    );
    chapter.can = vec![format!("Say what the main files of {} are for", code(name))];
    chapter.stops = stops;
    Some((name.to_owned(), chapter))
}

/// The question of a file. The kinds take turns.
fn question(
    index: &Index<'_>,
    f: usize,
    named: &[usize],
    missed: &BTreeSet<usize>,
    i: usize,
    seed: &str,
) -> Option<StopQuestion> {
    let ask = |kind: usize| match kind {
        0 => index.ask_who_uses(f, seed),
        1 => index.ask_any_user(index.used_by(f), missed, &index.file_code(f)),
        2 => index.ask_leans_on(f, seed),
        _ => {
            let called = |s: &&usize| {
                index.symbol(**s).kind == NodeKind::Function && index.callers(**s).next().is_some()
            };
            index.ask_callers(*named.iter().find(called)?, seed)
        }
    };
    (0..4).find_map(|j| ask((i + j) % 4))
}
