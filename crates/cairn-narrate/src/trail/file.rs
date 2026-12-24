//! From the answers to the trail file.

use std::collections::HashMap;

use cairn_core::trail::{
    PictureArrow, PictureZone, QuestionKind, StageKind, StageView, Starter, UnseenLink,
};
use serde::Serialize;

use super::answer::{
    BoxText, ExplainText, FlowText, Kind, Lesson, Outline, Place, QuestionText, SheetText, StopText,
};
use super::{Draft, Task, slug};

/// How many columns the big picture has.
const COLUMNS: f64 = 6.0;

fn is_false(b: &bool) -> bool {
    !b
}

/// A trail file, as `docs/design/learn.md` describes it. Its fields come in the
/// order in which a person reads them.
#[derive(Debug, Serialize)]
pub(super) struct File {
    #[serde(skip_serializing_if = "String::is_empty")]
    blurb: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    picture: Option<PictureDef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stack: Option<StackDef>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    purposes: Vec<PurposeDef>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    routes: Vec<RouteDef>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    starters: Vec<Starter>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    flows: Vec<FlowDef>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    chapters: Vec<ChapterDef>,
}

#[derive(Debug, Serialize)]
struct PictureDef {
    #[serde(skip_serializing_if = "Option::is_none")]
    zone: Option<PictureZone>,
    boxes: Vec<BoxDef>,
    arrows: Vec<PictureArrow>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    unseen: Vec<UnseenLink>,
}

#[derive(Debug, Serialize)]
struct BoxDef {
    id: String,
    row: u32,
    column: f64,
    width: f64,
    title: String,
    summary: String,
    #[serde(skip_serializing_if = "is_false")]
    outside: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    paths: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    words: Vec<String>,
}

#[derive(Debug, Serialize)]
struct StackDef {
    noun: String,
    parts: Vec<PartDef>,
}

#[derive(Debug, Serialize)]
struct PartDef {
    id: String,
    title: String,
    summary: String,
    paths: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    words: Vec<String>,
}

#[derive(Debug, Serialize)]
struct PurposeDef {
    id: String,
    title: String,
    summary: String,
    rule: String,
    code: Vec<Place>,
}

#[derive(Debug, Serialize)]
struct RouteDef {
    id: &'static str,
    title: &'static str,
    summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    stops: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
struct FlowDef {
    id: String,
    title: String,
    ask: String,
    actors: Vec<ActorDef>,
    steps: Vec<StepDef>,
    ways: Vec<WayDef>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    phases: Vec<PhaseDef>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    comparisons: Vec<ComparisonDef>,
}

#[derive(Debug, Serialize)]
struct ActorDef {
    id: String,
    title: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    words: Vec<String>,
}

#[derive(Debug, Serialize)]
struct StepDef {
    id: String,
    from: String,
    to: String,
    #[serde(skip_serializing_if = "is_false")]
    returns: bool,
    message: String,
    title: String,
    body: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    deep: Vec<String>,
    at: Place,
    #[serde(skip_serializing_if = "Option::is_none")]
    purpose: Option<String>,
}

#[derive(Debug, Serialize)]
struct WayDef {
    id: String,
    title: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    when: Vec<String>,
    steps: Vec<String>,
}

#[derive(Debug, Serialize)]
struct PhaseDef {
    title: String,
    steps: Vec<String>,
}

#[derive(Debug, Serialize)]
struct ComparisonDef {
    question: String,
    answers: Vec<String>,
}

#[derive(Debug, Serialize)]
struct ChapterDef {
    id: String,
    title: String,
    goal: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    can: Vec<String>,
    stage: StageKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    flow: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    explain: Option<ExplainText>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sheet: Option<SheetText>,
    stops: Vec<StopDef>,
}

#[derive(Debug, Serialize)]
struct StopDef {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    title: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    body: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    deep: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    comparison: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    asks: Vec<super::answer::AskText>,
    #[serde(skip_serializing_if = "Option::is_none")]
    idea: Option<IdeaDef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    trap: Option<super::answer::TrapText>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    boxes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    part: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    view: Option<StageView>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    parts: Vec<Place>,
    #[serde(skip_serializing_if = "Option::is_none")]
    question: Option<QuestionDef>,
}

#[derive(Debug, Serialize)]
struct IdeaDef {
    language: String,
    title: String,
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<Place>,
}

#[derive(Debug, Serialize)]
struct QuestionDef {
    kind: QuestionKind,
    text: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    hint: String,
    why: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    proof: Vec<Place>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    options: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    answers: Vec<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<Place>,
    #[serde(skip_serializing_if = "String::is_empty")]
    line: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    using: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    unused: bool,
}

/// The trail file that `draft` makes for the codebase `name`.
pub(super) fn file(name: &str, draft: &Draft) -> File {
    let Some(outline) = &draft.outline else {
        return File {
            blurb: String::new(),
            picture: None,
            stack: None,
            purposes: Vec::new(),
            routes: Vec::new(),
            starters: Vec::new(),
            flows: Vec::new(),
            chapters: Vec::new(),
        };
    };
    let mut flows = Vec::new();
    let mut chapters = Vec::new();
    let mut starters = Vec::new();
    for task in Task::chapters(outline) {
        let chapter = match task {
            Task::Flow(i) => draft.flow(i).map(|text| {
                let plan = &outline.flows[i];
                flows.push(flow_def(&plan.id, &plan.title, &plan.ask, text));
                flow_chapter(&plan.id, &plan.title, text)
            }),
            _ => draft.lesson(task).map(|l| chapter(task, l)),
        };
        let Some(chapter) = chapter else { continue };
        starters.extend(starter(task, outline, &chapter));
        chapters.push(chapter);
    }
    File {
        blurb: outline.blurb.clone(),
        picture: picture(name, outline),
        stack: stack(outline),
        purposes: outline
            .purposes
            .iter()
            .map(|p| PurposeDef {
                id: p.id.clone(),
                title: p.title.clone(),
                summary: p.summary.clone(),
                rule: p.rule.clone(),
                code: p.code.clone(),
            })
            .collect(),
        routes: routes(&chapters),
        starters,
        flows,
        chapters,
    }
}

fn picture(name: &str, outline: &Outline) -> Option<PictureDef> {
    if outline.boxes.len() < 2 {
        return None;
    }
    let mut in_row: HashMap<u32, u32> = HashMap::new();
    for b in &outline.boxes {
        *in_row.entry(b.row).or_insert(0) += 1;
    }
    let mut at: HashMap<u32, u32> = HashMap::new();
    let boxes = outline.boxes.iter().map(|b| {
        let width = COLUMNS / f64::from(in_row[&b.row]);
        let nth = at.entry(b.row).or_insert(0);
        let column = width * f64::from(*nth);
        *nth += 1;
        box_def(b, column, width)
    });
    let arrows = outline.links.iter().map(|a| PictureArrow {
        from: a.from.clone(),
        to: a.to.clone(),
    });
    let unseen = outline.links.iter().filter(|a| !a.why.is_empty());
    let unseen = unseen.map(|a| UnseenLink {
        from: a.from.clone(),
        to: a.to.clone(),
        why: a.why.clone(),
    });
    Some(PictureDef {
        zone: zone(name, &outline.boxes),
        boxes: boxes.collect(),
        arrows: arrows.collect(),
        unseen: unseen.collect(),
    })
}

fn box_def(b: &BoxText, column: f64, width: f64) -> BoxDef {
    BoxDef {
        id: b.id.clone(),
        row: b.row,
        // Two decimals are enough, and a third of six is written as 2.
        column: (column * 100.0).floor() / 100.0,
        width: (width * 100.0).floor() / 100.0,
        title: b.title.clone(),
        summary: b.summary.clone(),
        outside: b.outside,
        paths: b.paths.clone(),
        words: b.words.clone(),
    }
}

/// The frame around the program, when nothing from outside stands in it.
fn zone(name: &str, boxes: &[BoxText]) -> Option<PictureZone> {
    let rows = boxes.iter().filter(|b| !b.outside).map(|b| b.row);
    let (from_row, to_row) = (rows.clone().min()?, rows.max()?);
    let outside = |b: &BoxText| b.outside && (from_row..=to_row).contains(&b.row);
    let clear = boxes.iter().any(|b| b.outside) && !boxes.iter().any(outside);
    clear.then(|| PictureZone {
        from_row,
        to_row,
        label: name.to_owned(),
    })
}

fn stack(outline: &Outline) -> Option<StackDef> {
    if outline.parts.len() < 2 {
        return None;
    }
    let parts = outline.parts.iter().map(|p| PartDef {
        id: p.id.clone(),
        title: p.title.clone(),
        summary: p.summary.clone(),
        paths: p.paths.clone(),
        words: p.words.clone(),
    });
    Some(StackDef {
        noun: outline.noun.clone(),
        parts: parts.collect(),
    })
}

fn flow_def(id: &str, title: &str, ask: &str, f: &FlowText) -> FlowDef {
    FlowDef {
        id: id.to_owned(),
        title: title.to_owned(),
        ask: ask.to_owned(),
        actors: f
            .actors
            .iter()
            .map(|a| ActorDef {
                id: a.id.clone(),
                title: a.title.clone(),
                words: a.words.clone(),
            })
            .collect(),
        steps: f
            .steps
            .iter()
            .map(|s| StepDef {
                id: s.id.clone(),
                from: s.from.clone(),
                to: s.to.clone(),
                returns: s.returns,
                message: s.message.clone(),
                title: s.title.clone(),
                body: s.body.clone(),
                deep: s.deep.clone(),
                at: s.at.clone(),
                purpose: some(&s.purpose),
            })
            .collect(),
        ways: f
            .ways
            .iter()
            .map(|w| WayDef {
                id: w.id.clone(),
                title: w.title.clone(),
                when: w.when.clone(),
                steps: w.steps.clone(),
            })
            .collect(),
        phases: f
            .stretches
            .iter()
            .map(|s| PhaseDef {
                title: s.title.clone(),
                steps: s.steps.clone(),
            })
            .collect(),
        comparisons: f
            .ways_compared
            .iter()
            .map(|c| ComparisonDef {
                question: c.question.clone(),
                answers: c.answers.clone(),
            })
            .collect(),
    }
}

/// The lesson of a flow: a stop for each step, those of the usual way first.
fn flow_chapter(id: &str, title: &str, f: &FlowText) -> ChapterDef {
    let mut told: Vec<&str> = Vec::new();
    for step in f.ways.iter().flat_map(|w| &w.steps) {
        if !told.contains(&step.as_str()) {
            told.push(step);
        }
    }
    let steps = told
        .into_iter()
        .filter_map(|id| f.steps.iter().find(|s| s.id == id));
    let stops = steps.map(|step| StopDef {
        step: Some(step.id.clone()),
        question: step.question.first().map(question),
        ..bare(format!("{id}-{}", step.id))
    });
    ChapterDef {
        id: id.to_owned(),
        title: title.to_owned(),
        goal: f.goal.clone(),
        can: f.can.clone(),
        stage: StageKind::Flow,
        flow: Some(id.to_owned()),
        explain: Some(f.explain.clone()).filter(|e| !e.ask.is_empty()),
        sheet: Some(f.sheet.clone()).filter(|s| !s.question.is_empty()),
        stops: stops.collect(),
    }
}

/// The id of the chapter that `task` writes. A flow gives its own to its
/// chapter, and cannot take one of these.
pub(super) fn chapter_id(task: Task) -> &'static str {
    match task {
        Task::Picture => "picture",
        Task::Stack => "stack",
        Task::Ideas => "ideas",
        Task::Find => "find",
        Task::Change => "change",
        Task::Outline | Task::Flow(_) => "",
    }
}

fn chapter(task: Task, l: &Lesson) -> ChapterDef {
    let id = chapter_id(task);
    let (title, stage) = match task {
        Task::Picture => ("The big picture", StageKind::Picture),
        Task::Stack => ("How it stacks", StageKind::Stack),
        Task::Ideas => ("Core ideas", StageKind::Near),
        Task::Find => ("Find your way", StageKind::Map),
        Task::Change => ("Your first change", StageKind::Map),
        Task::Outline | Task::Flow(_) => ("", StageKind::Code),
    };
    let view = (task == Task::Change).then_some(StageView::Code);
    let ids = stop_ids(id, l);
    ChapterDef {
        id: id.to_owned(),
        title: title.to_owned(),
        goal: l.goal.clone(),
        can: l.can.clone(),
        stage,
        flow: None,
        explain: Some(l.explain.clone()).filter(|e| !e.ask.is_empty()),
        sheet: Some(l.sheet.clone()).filter(|s| !s.question.is_empty()),
        stops: ids
            .into_iter()
            .zip(&l.stops)
            .map(|(id, s)| stop(id, s, view))
            .collect(),
    }
}

/// The ids of the stops of a chapter, made from what they are about: when the
/// chapter is written anew, what the reader has read of it stays read.
pub(super) fn stop_ids(chapter: &str, l: &Lesson) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for (i, stop) in l.stops.iter().enumerate() {
        let words = slug(&stop.title);
        let first = if words.is_empty() {
            format!("{chapter}-{}", i + 1)
        } else {
            format!("{chapter}-{words}")
        };
        let mut id = first.clone();
        let mut n = i + 1;
        while ids.contains(&id) {
            id = format!("{first}-{n}");
            n += 1;
        }
        ids.push(id);
    }
    ids
}

fn bare(id: String) -> StopDef {
    StopDef {
        id,
        step: None,
        title: String::new(),
        body: Vec::new(),
        deep: Vec::new(),
        comparison: String::new(),
        asks: Vec::new(),
        idea: None,
        trap: None,
        boxes: Vec::new(),
        part: None,
        view: None,
        parts: Vec::new(),
        question: None,
    }
}

fn stop(id: String, s: &StopText, view: Option<StageView>) -> StopDef {
    let idea = s.idea.first().map(|i| IdeaDef {
        language: i.language.clone(),
        title: i.title.clone(),
        text: i.text.clone(),
        at: Some(i.at.clone()).filter(|at| !at.f.is_empty()),
    });
    StopDef {
        title: s.title.clone(),
        body: s.body.clone(),
        deep: s.deep.clone(),
        comparison: s.comparison.clone(),
        asks: s.readers_ask.clone(),
        idea,
        trap: s.trap.first().cloned(),
        boxes: s.boxes.clone(),
        part: some(&s.part),
        view,
        parts: s.at.clone(),
        question: s.question.first().map(question),
        ..bare(id)
    }
}

fn question(q: &QuestionText) -> QuestionDef {
    let mut out = QuestionDef {
        kind: match q.answered_by {
            Kind::Choose => QuestionKind::Choose,
            Kind::Order => QuestionKind::Order,
            Kind::Line => QuestionKind::Line,
            Kind::File => QuestionKind::File,
            Kind::Part => QuestionKind::Part,
        },
        text: q.ask.clone(),
        hint: q.hint.clone(),
        why: q.why.clone(),
        proof: q.proof.clone(),
        options: q.order.clone(),
        answers: Vec::new(),
        at: Some(q.at.clone()).filter(|at| !at.f.is_empty()),
        line: q.line.clone(),
        files: q.files.clone(),
        using: some(&q.using),
        unused: q.answered_by == Kind::Part && q.using.is_empty(),
    };
    if q.answered_by == Kind::Choose {
        // The right one stands anywhere, and at the same place each time.
        let mut options: Vec<(&String, bool)> = q.right.iter().map(|o| (o, true)).collect();
        options.extend(q.wrong.iter().map(|o| (o, false)));
        options.sort_by_key(|(o, _)| blake3::hash(format!("{}\n{o}", q.ask).as_bytes()).to_hex());
        out.answers = (0..options.len()).filter(|&i| options[i].1).collect();
        out.options = options.into_iter().map(|(o, _)| o.clone()).collect();
    }
    out
}

fn some(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

/// The question to begin a chapter with.
fn starter(task: Task, outline: &Outline, chapter: &ChapterDef) -> Option<Starter> {
    let (question, shows, glyph) = match task {
        Task::Outline => return None,
        Task::Picture => (
            "What are the parts, and what is each one for?",
            "A picture in layers",
            "layers",
        ),
        Task::Flow(i) => (
            outline.flows[i].ask.as_str(),
            "A sequence, step by step",
            "seq",
        ),
        Task::Stack => ("What leans on what?", "The parts and their arrows", "tree"),
        Task::Ideas => (
            "Which few things should I know first?",
            "The code, with what is around it",
            "ring",
        ),
        Task::Find => (
            "Something is broken. Where do I look?",
            "Problems to solve on the map",
            "map",
        ),
        Task::Change => (
            "How do I make my first change?",
            "A plan, step by step",
            "check",
        ),
    };
    if question.is_empty() {
        return None;
    }
    Some(Starter {
        question: question.to_owned(),
        shows: shows.to_owned(),
        stop: chapter.stops.first()?.id.clone(),
        glyph: glyph.to_owned(),
    })
}

/// Ways through the trail: all of it, and the parts that a reader with little
/// time or with a change in mind needs.
fn routes(chapters: &[ChapterDef]) -> Vec<RouteDef> {
    if chapters.len() < 2 {
        return Vec::new();
    }
    let all = |c: &ChapterDef| c.stops.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
    let mut out = vec![RouteDef {
        id: "all",
        title: "The whole trail",
        summary: format!("All {} chapters, at your own pace.", chapters.len()),
        stops: None,
    }];
    if let Some(picture) = chapters.iter().find(|c| c.id == "picture") {
        let mut stops = all(picture);
        let others = chapters.iter().filter(|c| c.id != "picture");
        let first = others.filter(|c| matches!(c.stage, StageKind::Stack | StageKind::Near));
        stops.extend(first.filter_map(|c| Some(c.stops.first()?.id.clone())));
        out.push(RouteDef {
            id: "quick",
            title: "In a hurry",
            summary: "Enough to follow a conversation about it.".to_owned(),
            stops: Some(stops),
        });
    }
    if chapters.iter().any(|c| c.id == "change") {
        let needed = |c: &&ChapterDef| ["stack", "find", "change"].contains(&c.id.as_str());
        let first = chapters[0].stops.first().map(|s| s.id.clone());
        let mut stops: Vec<String> = first.into_iter().collect();
        for id in chapters.iter().filter(needed).flat_map(all) {
            if !stops.contains(&id) {
                stops.push(id);
            }
        }
        out.push(RouteDef {
            id: "change",
            title: "I am here to change something",
            summary: "The parts you need before your first pull request.".to_owned(),
            stops: Some(stops),
        });
    }
    out
}
