//! Follow a request: one stop for each call of a chain, and one for the way
//! back.

use std::collections::HashSet;

use cairn_core::Path;
use cairn_core::trail::{
    Anchor, Chapter, FlowActor, FlowWay, QuestionKind, StageKind, StopQuestion, TrailAuthor,
    TrailFlow, TrailStep,
};

use super::{Maker, chapter as blank_chapter, chapter_id, minutes, stop, titled};
use crate::entry::EntryKind;
use crate::trail::index::{Ids, Index, Link};
use crate::trail::questions::blank;
use crate::trail::words::{a, capital, code, count, kind, number, returned, slug};

/// The most calls that a reader is asked to put in order.
const MOST_TO_ORDER: usize = 6;

/// The most return values the way back lists.
const MOST_BACK: usize = 6;

/// The chapter, and whether it begins where a program does.
pub(super) fn chapter(m: &mut Maker<'_>, path: &Path) -> Option<(bool, Chapter)> {
    let chain = chain(m.index, path);
    if chain.len() < 2 {
        return None;
    }
    let id = m.chapter_ids.take(chapter_id("request", path));
    let (actors, of) = actors(m.index, &chain);
    let actor = |i: usize| actors[of[i]].id.clone();

    let entry = m.input.entries.get(&m.index.symbol(chain[0]).id).copied();
    let program = matches!(entry, Some(EntryKind::Binary | EntryKind::Main));
    let mut steps = Vec::new();
    let mut stops = Vec::new();
    let mut said_how_sure = false;
    for (i, &s) in chain.iter().enumerate() {
        let told = tell(m.index, entry, &chain, i);
        let stop_id = m.ids.take(format!("{id}-{}", slug(&m.index.name(s))));
        let index = m.index;
        let arrived = i.checked_sub(1).and_then(|p| call(index, chain[p], s));
        let here = match i {
            0 if program => "the program starts here",
            0 => "the trail starts here",
            _ => "you are here",
        };
        let at = Anchor {
            confidence: arrived.map(|l| index.confidence(&l)),
            score: arrived.map(|l| Index::score(&l)),
            ..index.at_symbol(s, here)
        };
        let step = TrailStep {
            id: number_of(i),
            from: actor(i.saturating_sub(1)),
            to: actor(i),
            returns: false,
            message: if i == 0 {
                "starts here".to_owned()
            } else {
                index.name(s)
            },
            title: told.title.clone(),
            body: told.body.clone(),
            deep: Vec::new(),
            at: Some(Anchor {
                note: None,
                ..at.clone()
            }),
            purpose: None,
        };
        let mut read = vec![index.at_symbol(s, code(&index.name(s)))];
        if let Some(&next) = chain.get(i + 1)
            && let Some(link) = call(index, s, next)
        {
            let note = format!("hands over to {}", code(&index.name(next)));
            let line = index.line_naming(&link, &index.symbol(next).name);
            read.push(index.at_link(&link, line, note));
        }
        let mut deep = Vec::new();
        if let Some(link) = arrived
            && index.is_inferred(&link)
            && !std::mem::replace(&mut said_how_sure, true)
        {
            deep.push(how_sure(index, &link));
        }
        let question = question(index, &chain, i, &stop_id);
        let mut stop = stop(stop_id, told.title, vec![at]);
        stop.short = told.short;
        stop.body = told.body;
        stop.deep = deep;
        stop.step = Some(step.id.clone());
        stop.code = read;
        stop.question = question;
        stop.idea = m.idea(s);
        stop.minutes = minutes(&stop);
        steps.push(step);
        stops.push(stop);
    }

    let index = m.index;
    let back = way_back(index, &chain);
    let step = TrailStep {
        id: number_of(chain.len()),
        from: actor(chain.len() - 1),
        to: actor(0),
        returns: true,
        message: "the results travel back".to_owned(),
        title: "And back up again".to_owned(),
        body: vec![back.body.clone()],
        deep: Vec::new(),
        at: Some(Anchor {
            note: None,
            ..back.part.clone()
        }),
        purpose: None,
    };
    let mut last = stop(
        m.ids.take(format!("{id}-back")),
        step.title.clone(),
        vec![back.part],
    );
    last.short = back.short;
    last.body.clone_from(&step.body);
    last.step = Some(step.id.clone());
    last.code = back.code;
    last.question = order(index, &chain);
    last.minutes = minutes(&last);
    steps.push(step);
    stops.push(last);

    let (first, deepest) = (chain[0], chain[chain.len() - 1]);
    let flow = TrailFlow {
        id: format!("{id}-flow"),
        title: titled("Follow a request", path),
        ask: format!("What happens when {} runs?", code(&index.name(first))),
        author: TrailAuthor::Graph,
        ways: vec![FlowWay {
            id: "all".to_owned(),
            title: "Start to finish".to_owned(),
            when: Vec::new(),
            steps: steps.iter().map(|s| s.id.clone()).collect(),
        }],
        actors,
        steps,
        phases: Vec::new(),
        comparisons: Vec::new(),
    };
    let mut chapter = blank_chapter(
        id,
        flow.title.clone(),
        format!(
            "Follow the calls from {} down to {}, and back.",
            code(&index.name(first)),
            code(&index.name(deepest))
        ),
        StageKind::Flow,
    );
    if flow.actors.len() > 1 {
        let files = number(flow.actors.len());
        chapter
            .can
            .push(format!("Name the {files} files a request passes"));
    }
    chapter.can.extend([
        "Say which function hands over to which".to_owned(),
        "Find each of them on the map".to_owned(),
    ]);
    chapter.flow = Some(flow.id.clone());
    chapter.stops = stops;
    m.flows.push(flow);
    Some((program, chapter))
}

/// The symbols of the path, as far as each really calls the next.
fn chain(index: &Index<'_>, path: &Path) -> Vec<usize> {
    let mut chain: Vec<usize> = Vec::new();
    for step in &path.steps {
        let Some(s) = step.focus.first().and_then(|id| index.find(id)) else {
            break;
        };
        if let Some(&before) = chain.last()
            && (chain.contains(&s) || call(index, before, s).is_none())
        {
            break;
        }
        chain.push(s);
    }
    chain
}

/// The call from `a` to `b`.
fn call(index: &Index<'_>, a: usize, b: usize) -> Option<Link> {
    index.calls(a).find(|l| l.to() == Some(b)).copied()
}

fn number_of(i: usize) -> String {
    (i + 1).to_string()
}

/// The files of the chain, in the order it meets them, and for each of its
/// symbols the position of its file among them.
fn actors(index: &Index<'_>, chain: &[usize]) -> (Vec<FlowActor>, Vec<usize>) {
    let mut actors: Vec<FlowActor> = Vec::new();
    let mut files: Vec<usize> = Vec::new();
    let mut of = Vec::with_capacity(chain.len());
    // `src/a-b.rs` and `src/a/b.rs` have one slug.
    let mut ids = Ids::default();
    for &s in chain {
        let file = index.file_of(s);
        let at = files.iter().position(|f| *f == file).unwrap_or_else(|| {
            files.push(file);
            actors.push(FlowActor {
                id: ids.take(slug(&index.file(file).path)),
                title: without_extension(index.short(file)).to_owned(),
                words: Vec::new(),
            });
            files.len() - 1
        });
        let name = index.name(s);
        if !actors[at].words.contains(&name) {
            actors[at].words.push(name);
        }
        of.push(at);
    }
    (actors, of)
}

fn without_extension(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, end)) if !stem.is_empty() && !end.contains('/') => stem,
        _ => name,
    }
}

/// What a stop says.
struct Told {
    title: String,
    short: String,
    body: Vec<String>,
}

fn tell(index: &Index<'_>, entry: Option<EntryKind>, chain: &[usize], i: usize) -> Told {
    let s = chain[i];
    let symbol = index.symbol(s);
    let file = index.file_code(index.file_of(s));
    let what = kind(symbol.kind, &index.file(index.file_of(s)).path);
    // Two steps with the same name are told apart by their files.
    let named = |s: usize, other: usize| {
        let name = index.name(s);
        if index.name(other) == name {
            format!("{} in {}", code(&name), index.file_code(index.file_of(s)))
        } else {
            code(&name)
        }
    };
    let lines = count((symbol.span.end - symbol.span.start + 1) as usize, "line");
    let before = i.checked_sub(1).map(|p| chain[p]);
    let others: Vec<usize> = index
        .callers(s)
        .filter_map(Link::from)
        .filter(|by| Some(*by) != before)
        .collect();
    let tests = others.iter().filter(|&&by| index.is_test(by)).count();
    let known: HashSet<usize> = others.iter().copied().chain(before).collect();
    let sure = !index.seems_called(s, &known);
    let also = also_called(others.len() - tests, tests, before.is_some(), sure);

    let mut body = Vec::new();
    let (title, short);
    if let Some(before) = before {
        let (from, to) = (named(before, s), named(s, before));
        title = format!("{from} calls {to}");
        short = format!("{} of {lines} in {file}.", capital(&a(what)));
        let mut text = format!(
            "{from} has just called {to} {{1}}. It is {} of {lines}",
            a(what)
        );
        match &symbol.owner {
            Some(owner) => text.push_str(&format!(", and it belongs to {}.", code(owner))),
            None => text.push_str(&format!(" in {file}.")),
        }
        body.push(text);
        body.push(also.unwrap_or_else(|| {
            let none = if sure {
                "Nothing else calls it."
            } else {
                "The graph has no other call of it."
            };
            none.to_owned()
        }));
    } else {
        let name = code(&index.name(s));
        title = format!("It starts in {name}");
        let program = matches!(entry, Some(EntryKind::Binary | EntryKind::Main));
        short = if program {
            format!("The program begins in {file}.")
        } else {
            format!("The trail begins in {file}.")
        };
        let begins = match entry {
            Some(EntryKind::Binary | EntryKind::Main) => "Every run begins here.",
            Some(EntryKind::LibraryApi) => "Code that uses this library calls in here.",
            Some(EntryKind::Test) => "No program starts here, so the trail begins in a test.",
            _ => "The trail begins here.",
        };
        let mut text = format!("{begins} {name} is {} in {file} {{1}}", a(what));
        if let Some(also) = also {
            body.push(format!("{text}."));
            body.push(also);
        } else {
            text.push_str(if sure {
                ", and nothing else in this codebase calls it."
            } else {
                ". The graph has no call of it."
            });
            body.push(text);
        }
    }
    if i + 1 == chain.len() {
        body.push(if index.calls(s).next().is_some() {
            "The trail ends here. What it calls after this is a detail.".to_owned()
        } else if index.seems_to_call(s) {
            "The graph has no call from here, so this is as deep as the trail goes.".to_owned()
        } else {
            "It calls nothing else in this codebase, so this is as deep as the trail goes."
                .to_owned()
        });
    }
    let short = symbol.summary.clone().unwrap_or(short);
    Told { title, short, body }
}

/// Who calls it beside the step before. `sure` says whether the code has no more
/// calls than the graph.
fn also_called(places: usize, tests: usize, on_trail: bool, sure: bool) -> Option<String> {
    let does = |n: usize| if n == 1 { "does" } else { "do" };
    Some(match (places, tests) {
        (0, 0) => return None,
        (0, n) if !sure => {
            let call = if n == 1 { "calls" } else { "call" };
            format!("{} {call} it too.", capital(&count(n, "test")))
        }
        (0, n) if on_trail => {
            format!(
                "Outside this trail, it is called only by {}.",
                count(n, "test")
            )
        }
        (0, n) => format!("It is called only by {}.", count(n, "test")),
        (p, n) => {
            let other = if on_trail { "other place" } else { "place" };
            let calls = if p == 1 { "calls" } else { "call" };
            let too = if on_trail { " too" } else { "" };
            let mut text = format!("{} {calls} it{too}", capital(&count(p, other)));
            if n > 0 {
                text.push_str(&format!(", and so {} {}", does(n), count(n, "test")));
            }
            text.push('.');
            text
        }
    })
}

/// What it means that a call was worked out and not seen.
fn how_sure(index: &Index<'_>, link: &Link) -> String {
    let share = match index.inferred_calls {
        100 => "Every call in this codebase is".to_owned(),
        n => format!("{n}% of the calls in this codebase are"),
    };
    format!(
        "This call is not certain. It was worked out from the code, with a score of {:.2}. \
         {share} marked this way, so check it against the code when it matters.",
        Index::score(link)
    )
}

/// The question of a stop. The kinds take turns, so that two stops in a row
/// do not ask alike.
fn question(index: &Index<'_>, chain: &[usize], i: usize, seed: &str) -> Option<StopQuestion> {
    let s = chain[i];
    let next = chain.get(i + 1).copied();
    let ask = |kind: usize| match kind {
        0 => {
            let next = next?;
            index.ask_line(s, &call(index, s, next)?, next)
        }
        1 => index.ask_calls(s, seed),
        2 => {
            let next = next.filter(|&n| index.file_of(n) != index.file_of(s))?;
            let text = format!(
                "The next call goes to {}. Click the file you expect it in.",
                code(&index.name(next))
            );
            index.ask_where(next, Some(text))
        }
        _ => (i > 0 && index.callers(s).nth(1).is_some())
            .then(|| index.ask_callers(s, seed))
            .flatten(),
    };
    (0..4).find_map(|j| ask((i + j) % 4))
}

/// What the way back shows.
struct Back {
    short: String,
    body: String,
    part: Anchor,
    code: Vec<Anchor>,
}

fn way_back(index: &Index<'_>, chain: &[usize]) -> Back {
    let gives: Vec<(usize, &str)> = chain
        .iter()
        .filter_map(|&s| Some((s, returned(index.symbol(s).signature.as_deref()?)?)))
        .collect();
    let deepest = gives.last().map_or(chain[chain.len() - 1], |g| g.0);
    let mut short = "Each call returns to its caller.".to_owned();
    let mut body = "Every call on this trail returns to the one before it.".to_owned();
    if let [(first, last_shape), .., (last, first_shape)] = gives[..] {
        let (first, last) = (code(&index.name(first)), code(&index.name(last)));
        let (from, to) = (code(first_shape), code(last_shape));
        body.push_str(&format!(" {last} gives back {from} {{1}}, and "));
        if first_shape == last_shape {
            body.push_str(&format!("{first} gives back the same type."));
        } else {
            short = "Each call returns to its caller, and the answer changes shape on the way."
                .to_owned();
            body.push_str(&format!(
                "by the time it reaches {first} it has become {to}."
            ));
        }
    }
    let read: Vec<Anchor> = gives
        .iter()
        .rev()
        .take(MOST_BACK)
        .map(|(s, shape)| index.at_symbol(*s, format!("gives back {}", code(shape))))
        .collect();
    let part = index.at_symbol(deepest, "the deepest answer");
    Back {
        short,
        body,
        code: if read.is_empty() {
            vec![part.clone()]
        } else {
            read
        },
        part,
    }
}

/// Put the calls in order.
fn order(index: &Index<'_>, chain: &[usize]) -> Option<StopQuestion> {
    let mut names: Vec<String> = Vec::new();
    for &s in chain {
        let name = code(&index.name(s));
        if !names.contains(&name) && names.len() < MOST_TO_ORDER {
            names.push(name);
        }
    }
    if names.len() < 3 {
        return None;
    }
    let mut q = blank(
        QuestionKind::Order,
        "Put the calls in order, from the first to the last.".to_owned(),
        "This is the order in which they are called. The answers come back in the opposite order."
            .to_owned(),
    );
    q.options = names;
    q.proof = chain
        .windows(2)
        .filter_map(|pair| {
            let link = call(index, pair[0], pair[1])?;
            let (from, to) = (code(&index.name(pair[0])), code(&index.name(pair[1])));
            let line = index.line_naming(&link, &index.symbol(pair[1]).name);
            Some(index.at_link(&link, line, format!("{from} calls {to}")))
        })
        .take(MOST_TO_ORDER - 1)
        .collect();
    Some(q)
}
