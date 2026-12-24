//! Core ideas: the names that the rest of the code is built from.

use std::collections::HashSet;

use cairn_core::trail::{Chapter, StageKind};
use cairn_core::{NodeKind, Path};

use super::{Maker, chapter as blank_chapter, chapter_id, minutes, stop, titled};
use crate::trail::index::Index;
use crate::trail::questions::more_by_the_code;
use crate::trail::words::{a, capital, code, count, kind, list, slug};

/// The most methods or variants that are all named.
const NAME_ALL: usize = 6;

pub(super) fn chapter(m: &mut Maker<'_>, path: &Path) -> Option<Chapter> {
    let id = m.chapter_ids.take(chapter_id("core", path));
    let mut stops = Vec::new();
    let mut met: Vec<String> = Vec::new();
    for step in &path.steps {
        let Some(s) = step.focus.first().and_then(|id| m.index.find(id)) else {
            continue;
        };
        let index = m.index;
        let symbol = index.symbol(s);
        let name = index.name(s);
        let using = index.files_using(s);
        if symbol.kind == NodeKind::Impl
            || !index.is_named(s)
            || met.contains(&name)
            || using.is_empty()
        {
            continue;
        }
        let file = index.file(index.file_of(s));
        let what = kind(symbol.kind, &file.path);
        let is_enum = symbol.kind == NodeKind::Enum;
        let mut said = HashSet::new();
        let held: Vec<String> = index
            .children(s)
            .into_iter()
            .filter(|&c| match index.symbol(c).kind {
                NodeKind::Variant => is_enum,
                NodeKind::Method | NodeKind::Function => !is_enum,
                _ => false,
            })
            .map(|c| code(&index.symbol(c).name))
            // Such as the `fmt` of two traits.
            .filter(|name| said.insert(name.clone()))
            .collect();
        let held_word = if is_enum { "variant" } else { "method" };

        let mut first = format!(
            "{} is {} in {} {{1}}.",
            code(&name),
            a(what),
            index.file_code(index.file_of(s))
        );
        if !held.is_empty() {
            let (between, names) = if held.len() <= NAME_ALL {
                (": ", &held[..])
            } else {
                (", among them ", &held[..4])
            };
            let how_many = count(held.len(), held_word);
            first.push_str(&format!(" It has {how_many}{between}{}.", list(names)));
        }
        let most: Vec<String> = Index::by_count(&using)
            .iter()
            .take(2)
            .map(|n| index.file_code(n.file))
            .collect();
        let others = count(using.len(), "other file");
        let mut second = match most.as_slice() {
            [only] => format!("{} uses it: {only}.", capital(&others)),
            most => format!("{} use it, most of all {}.", capital(&others), list(most)),
        };
        let missed = index.missed(&using, &[s]);
        if !missed.is_empty() {
            second.push_str(&more_by_the_code(missed.len()));
        }

        let id = m.ids.take(format!("{id}-{}", slug(&name)));
        let ask_files = || index.ask_files_using(s, &id);
        let ask_map = || index.ask_any_user(&using, &missed, &code(&name));
        let question = if stops.len() % 2 == 0 {
            ask_files().or_else(ask_map)
        } else {
            ask_map().or_else(ask_files)
        };
        let mut read = vec![index.at_symbol(s, "the definition")];
        let own = index.file_of(s);
        let outside = index.into(s).iter().filter(|l| index.user_of(l) != own);
        read.extend(outside.take(2).map(|l| {
            let note = format!("used in {}", index.file_code(index.user_of(l)));
            index.at_link(l, index.line_naming(l, &symbol.name), note)
        }));

        let mut stop = stop(id, code(&name), vec![index.at_symbol(s, what)]);
        stop.short = symbol.summary.clone().unwrap_or_else(|| {
            let with = if held.is_empty() {
                String::new()
            } else {
                format!(" with {}", count(held.len(), held_word))
            };
            format!("{}{with}, used by {others}.", capital(&a(what)))
        });
        stop.body = vec![first, second];
        stop.code = read;
        stop.question = question;
        stop.idea = m.idea(s);
        stop.minutes = minutes(&stop);
        met.push(name);
        stops.push(stop);
    }
    let names: Vec<&str> = stops.iter().take(3).map(|s| s.title.as_str()).collect();
    let (verb, defined) = match names.len() {
        0 => return None,
        1 => ("is", "Find where it is defined"),
        _ => ("are", "Find where each one is defined"),
    };
    let mut chapter = blank_chapter(
        id,
        titled("Core ideas", path),
        "Meet the names that the rest of the code is built from.".to_owned(),
        StageKind::Near,
    );
    chapter.can = vec![
        format!("Say what {} {verb} for", list(&names)),
        defined.to_owned(),
    ];
    chapter.stops = stops;
    Some(chapter)
}
