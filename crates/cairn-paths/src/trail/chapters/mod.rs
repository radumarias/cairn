//! The chapters, one module for each kind.

mod areas;
mod core;
mod inside;
mod request;

use std::collections::BTreeSet;

use cairn_core::Path;
use cairn_core::PathKind;
use cairn_core::trail::{
    Anchor, Chapter, LanguageNote, Stack, StageKind, Starter, Stop, TrailAuthor, TrailFlow,
};
use cairn_enrich::concepts::{Concept, tag_source};

use super::Input;
use super::index::{Ids, Index, extension};
use super::words::code;
use crate::atlas::read_text;

/// How many words a reader takes in a minute.
const WORDS_A_MINUTE: f64 = 170.0;

/// What the chapters are made with.
pub(super) struct Maker<'a> {
    input: &'a Input<'a>,
    /// Whether they stand beside a written trail.
    aside: bool,
    index: &'a Index<'a>,
    /// The ids of the stops so far.
    ids: Ids,
    /// The ids of the chapters so far.
    chapter_ids: Ids,
    /// The ideas of the language that were explained already.
    explained: BTreeSet<Concept>,
    flows: Vec<TrailFlow>,
}

/// Everything that is made at once.
pub(super) struct Made {
    pub chapters: Vec<Chapter>,
    pub flows: Vec<TrailFlow>,
    pub starters: Vec<Starter>,
}

/// The chapters of the graph. When they stand `aside` a written trail, they
/// leave out files that only hold settings. `areas` says whether there is one
/// about the areas, which every written trail begins with.
pub(super) fn make<'a>(
    input: &'a Input<'a>,
    index: &'a Index<'a>,
    aside: bool,
    areas: bool,
) -> Made {
    let mut m = Maker {
        input,
        index,
        aside,
        ids: Ids::default(),
        chapter_ids: Ids::default(),
        explained: BTreeSet::new(),
        flows: Vec::new(),
    };
    let of = |kind: PathKind| input.paths.iter().filter(move |p| p.kind == kind);
    let land = areas::Land::of(index);
    let mut chapters = Vec::new();
    let mut starters = Vec::new();

    if areas && let Some(chapter) = areas::chapter(&mut m, &land) {
        starters.push(starter(
            &chapter,
            "What are the parts, and which one leans on which?",
            "A stack of parts",
            "layers",
        ));
        chapters.push(chapter);
    }
    // In a system a program says more than a library that only waits for one.
    let mut runs: Option<(bool, Starter)> = None;
    for path in of(PathKind::FollowRequest) {
        if let Some((program, chapter)) = request::chapter(&mut m, path) {
            if runs.as_ref().is_none_or(|(p, _)| program && !p) {
                let ask = match m.flows.last() {
                    Some(flow) if !program => flow.ask.as_str(),
                    _ => "What happens when the program runs?",
                };
                let starter = starter(&chapter, ask, "A sequence, call by call", "seq");
                runs = Some((program, starter));
            }
            chapters.push(chapter);
        }
    }
    starters.extend(runs.map(|(_, starter)| starter));
    let mut first = true;
    for path in of(PathKind::CoreAbstractions) {
        if let Some(chapter) = core::chapter(&mut m, path) {
            if std::mem::take(&mut first) {
                let what = &chapter.stops[0].title;
                let change = format!("What notices when I change {what}?");
                starters.push(starter(
                    &chapter,
                    "Which names will I meet everywhere?",
                    "The most used types",
                    "ring",
                ));
                starters.push(starter(
                    &chapter,
                    &change,
                    "Everything that uses it",
                    "rings",
                ));
            }
            chapters.push(chapter);
        }
    }
    first = true;
    for path in of(PathKind::AreaDeepDive) {
        if let Some((name, chapter)) = inside::chapter(&mut m, path) {
            if std::mem::take(&mut first) {
                let which = format!("Which file of {} do I read first?", code(&name));
                starters.push(starter(
                    &chapter,
                    &which,
                    "The files in a sensible order",
                    "bars",
                ));
            }
            chapters.push(chapter);
        }
    }
    Made {
        chapters,
        flows: m.flows,
        starters,
    }
}

fn starter(chapter: &Chapter, question: &str, shows: &str, glyph: &str) -> Starter {
    Starter {
        question: question.to_owned(),
        shows: shows.to_owned(),
        stop: chapter.stops[0].id.clone(),
        glyph: glyph.to_owned(),
    }
}

/// In a system, the repository a path is about, which its title ends with.
fn repo_of(path: &Path) -> Option<&str> {
    let (repo, _) = path.id.as_str().split_once('/')?;
    path.title.ends_with(&format!(" ({repo})")).then_some(repo)
}

/// `title`, and in a system the repository it is about.
fn titled(title: &str, path: &Path) -> String {
    match repo_of(path) {
        Some(repo) => format!("{title} in {repo}"),
        None => title.to_owned(),
    }
}

/// `id`, and in a system the repository with it.
fn chapter_id(id: &str, path: &Path) -> String {
    match repo_of(path) {
        Some(repo) => format!("g-{}-{id}", super::words::slug(repo)),
        None => format!("g-{id}"),
    }
}

/// The areas and which one leans on which.
pub(super) fn stack(index: &Index<'_>) -> Option<Stack> {
    areas::Land::of(index).stack(index)
}

/// A chapter with nothing written by hand in it.
fn chapter(id: String, title: String, goal: String, stage: StageKind) -> Chapter {
    Chapter {
        id,
        title,
        goal,
        can: Vec::new(),
        author: TrailAuthor::Graph,
        aside: false,
        stage,
        flow: None,
        explain: None,
        sheet: None,
        drawing: None,
        stops: Vec::new(),
    }
}

/// A stop about `parts`, which are also what there is to read.
fn stop(id: String, title: String, parts: Vec<Anchor>) -> Stop {
    Stop {
        id,
        title,
        short: String::new(),
        body: Vec::new(),
        deep: Vec::new(),
        comparison: None,
        asks: Vec::new(),
        idea: None,
        trap: None,
        boxes: Vec::new(),
        part: None,
        step: None,
        around: None,
        reach_of: None,
        view: None,
        code: parts.clone(),
        parts,
        question: None,
        drawing: None,
        minutes: 1.0,
    }
}

/// About how long a stop takes: its words, a look at the code and the
/// question, in half minutes.
pub(super) fn minutes(stop: &Stop) -> f64 {
    let texts = std::iter::once(&stop.short)
        .chain(&stop.body)
        .chain(&stop.deep)
        .chain(&stop.comparison)
        .chain(stop.idea.iter().map(|i| &i.text))
        .chain(stop.trap.iter().flat_map(|t| [&t.said, &t.right]));
    let words: usize = texts.map(|t| t.split_whitespace().count()).sum();
    let question = if stop.question.is_some() { 0.7 } else { 0.0 };
    let look = if stop.code.is_empty() { 0.0 } else { 0.6 };
    #[expect(clippy::cast_precision_loss, reason = "a few hundred words")]
    let minutes = words as f64 / WORDS_A_MINUTE + question + look;
    ((minutes * 2.0).round() / 2.0).max(1.0)
}

impl Maker<'_> {
    /// A lesson on the first idea of the language in the lines of `s` that no
    /// stop has explained yet. The ones that say most about a design come
    /// first.
    fn idea(&mut self, s: usize) -> Option<LanguageNote> {
        const ORDER: [Concept; 13] = [
            Concept::Trait,
            Concept::TraitImpl,
            Concept::Generics,
            Concept::TryOperator,
            Concept::Match,
            Concept::TraitBounds,
            Concept::InherentImpl,
            Concept::DynTrait,
            Concept::Lifetimes,
            Concept::AsyncFn,
            Concept::IfLet,
            Concept::Closure,
            Concept::MacroUse,
        ];
        let file = self.index.file(self.index.file_of(s));
        if extension(&file.path) != "rs" {
            return None;
        }
        let span = self.index.symbol(s).span;
        let tags = tag_source(&read_text(self.input.roots, &file.path)?).ok()?;
        let inside =
            |t: &&cairn_enrich::concepts::Tag| t.span.start >= span.start && t.span.end <= span.end;
        let tag = ORDER
            .into_iter()
            .filter(|c| !self.explained.contains(c))
            .find_map(|c| tags.iter().filter(inside).find(|t| t.concept == c))?;
        self.explained.insert(tag.concept);
        Some(LanguageNote {
            language: "Rust".to_owned(),
            title: tag.concept.title().to_owned(),
            text: tag.concept.explanation().trim().to_owned(),
            at: Some(Anchor {
                file: file.path.clone(),
                span: Some(cairn_core::Span {
                    start: tag.span.start,
                    end: tag.span.start,
                }),
                node: None,
                note: None,
                confidence: None,
                score: None,
            }),
            author: TrailAuthor::Graph,
        })
    }
}
