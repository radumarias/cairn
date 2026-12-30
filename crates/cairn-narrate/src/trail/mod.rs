//! A trail written by the developer's own agent, for `cairn trail write`.
//!
//! The first request shows the agent which files there are, what is in them and
//! who uses whom, and asks for an [`Outline`](answer::Outline): the big picture,
//! the parts, and what the chapters are to be about. One request for each chapter
//! follows ([`Task`]), with the code that the outline names. No request asks for
//! more than one chapter, so each has room for the code it is about, and a
//! failure costs one chapter.
//!
//! Nothing an answer says about the code is taken on trust. Every place in it is
//! looked up through [`Code`], arrows of the big picture need a link of the graph
//! or a reason, and a question for a part gets its answer from the code. What
//! does not hold is sent back once, with the reasons, and then left out
//! ([`Writer::write`]). The file is read at the end as Cairn will read it, so
//! that what is saved has no problem in it.
//!
//! [`Desk`] keeps the unfinished work in `.cairn/cache/`, saves the result as
//! `.cairn/trail/agent.json`, and leaves that file alone once a person has
//! changed it.
//!
//! Requests go through `cairn-agent` alone, and the agent runs in none of the
//! repositories (R3).

mod answer;
mod blocks;
mod check;
mod desk;
mod file;
mod ground;
mod prompt;

#[cfg(test)]
mod tests;

use cairn_agent::{AgentError, Provider};
use cairn_core::Span;
use cairn_core::atlas::Atlas;
use cairn_core::trail::{Anchor, Trail, TrailProblem};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub use answer::Place;
pub use desk::{Desk, DeskError, Standing};

use answer::{FlowText, Kind, Lesson, Outline, Subject};
use check::{Check, Checked};
use ground::Ground;

use crate::domain::{BuildOptions, request};
use crate::modules::Module;
use crate::narration::SourceText;

/// The version of the requests. Work that an older one began is not gone on
/// with.
pub const PROMPT_VERSION: &str = "trail-2";

/// The trail file that is written, in `.cairn/trail`.
pub const TRAIL_FILE: &str = "agent.json";

/// How many requests a trail takes beside those for its flows, without those
/// that send an answer back.
const TASKS: usize = 6;

/// About how many bytes of the repository one request shows.
const ROOM: usize = 100 * 1024;

const MAX_KEYS: usize = 8;
const MAX_PLACES: usize = 5;
const MAX_PROOF: usize = 3;
const MAX_ACTORS: usize = 6;
const MAX_STEPS: usize = 14;
const MAX_WAYS: usize = 3;

/// The most boxes that stand side by side in the big picture.
const MAX_IN_ROW: usize = 4;

/// The most of each thing in an [`Outline`]. A codebase of many modules has room
/// for more than one of a few.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Limits {
    boxes: usize,
    arrows: usize,
    parts: usize,
    purposes: usize,
    /// Each is a request, and a chapter.
    flows: usize,
    ideas: usize,
}

impl Limits {
    /// Up to this many modules the least is enough.
    const FEW: usize = 6;

    /// The limits for a codebase that divides into `modules`.
    fn of(modules: &[Module]) -> Self {
        Self::for_modules(modules.iter().filter(|m| m.is_main()).count())
    }

    /// The limits for a codebase with this many modules of its own
    /// ([`Module::is_main`]).
    fn for_modules(modules: usize) -> Self {
        let more = modules.saturating_sub(Self::FEW);
        let grow = |least: usize, each: usize, most: usize| (least + more / each).min(most);
        let boxes = grow(9, 4, 16);
        Self {
            boxes,
            arrows: 2 * boxes - 2,
            parts: grow(10, 2, 18),
            purposes: grow(6, 5, 12),
            flows: grow(3, 4, 10),
            ideas: grow(6, 8, 10),
        }
    }
}

/// The most stops of the chapter that `task` writes. One that goes through the
/// boxes has more when there are more of them.
fn most_stops(task: Task, outline: &Outline) -> usize {
    match task {
        Task::Picture => outline
            .boxes
            .iter()
            .filter(|b| !b.outside)
            .count()
            .clamp(10, 14),
        _ => 10,
    }
}

/// How a question of a flow is answered.
const FLOW_KINDS: &[Kind] = &[Kind::Choose, Kind::Line, Kind::Order];

/// The most problems that are sent back.
const MAX_FAULTS: usize = 40;

/// What the codebase says, for who writes about it.
#[derive(Clone, Copy)]
pub struct Material<'a> {
    /// The text of its README.
    pub readme: Option<&'a str>,
    /// Its files, symbols and links.
    pub atlas: &'a Atlas,
    /// The text of its files.
    pub source: &'a dyn SourceText,
    /// Looks places up.
    pub code: &'a dyn Code,
}

impl std::fmt::Debug for Material<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Material")
            .field("name", &self.atlas.name)
            .finish_non_exhaustive()
    }
}

impl Material<'_> {
    fn text(&self, file: &str) -> Option<String> {
        let all = Span {
            start: 1,
            end: u32::MAX,
        };
        // Only what is on the map: no file that keeps a secret.
        let files = &self.atlas.files;
        files
            .binary_search_by(|f| f.path.as_str().cmp(file))
            .ok()
            .and_then(|_| self.source.lines(file, all))
    }
}

/// Looks up what a trail file says, as Cairn does when it reads one.
pub trait Code {
    /// Where a place is, or why it is not there.
    fn find(&self, place: &Place) -> Result<Anchor, String>;

    /// Whether exactly one line of `at`, which has no `m`, holds `line`.
    fn find_line(&self, at: &Place, line: &str) -> Result<(), String>;

    /// The trail when [`TRAIL_FILE`] holds `text`.
    fn trail(&self, text: &str) -> Trail;
}

/// One request to the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Task {
    /// What the codebase is made of, and what the chapters are to be about.
    Outline,
    /// The chapter about the big picture.
    Picture,
    /// The flow at this position of the outline, with its chapter.
    Flow(usize),
    /// The chapter about who leans on whom.
    Stack,
    /// The chapter about the core ideas.
    Ideas,
    /// The chapter that asks which file to open.
    Find,
    /// The chapter about a first change.
    Change,
}

impl Task {
    /// The chapters that an outline gives something to write about, in the order
    /// of the trail.
    fn chapters(outline: &Outline) -> Vec<Task> {
        let mut out = Vec::new();
        if outline.boxes.len() >= 2 {
            out.push(Task::Picture);
        }
        out.extend((0..outline.flows.len()).map(Task::Flow));
        if outline.parts.len() >= 2 {
            out.push(Task::Stack);
        }
        if outline.ideas.len() >= 2 {
            out.push(Task::Ideas);
        }
        out.push(Task::Find);
        if !outline.change.key.is_empty() {
            out.push(Task::Change);
        }
        out
    }
}

/// What has been written so far.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Draft {
    /// The [`PROMPT_VERSION`] it was begun with.
    version: String,
    outline: Option<Outline>,
    picture: Option<Lesson>,
    flows: Vec<Option<FlowText>>,
    stack: Option<Lesson>,
    ideas: Option<Lesson>,
    find: Option<Lesson>,
    change: Option<Lesson>,
    /// The chapters that the agent was asked for and of which nothing held. They
    /// are not asked for again.
    given_up: Vec<Task>,
}

impl Draft {
    fn lesson(&self, task: Task) -> Option<&Lesson> {
        match task {
            Task::Picture => self.picture.as_ref(),
            Task::Stack => self.stack.as_ref(),
            Task::Ideas => self.ideas.as_ref(),
            Task::Find => self.find.as_ref(),
            Task::Change => self.change.as_ref(),
            Task::Outline | Task::Flow(_) => None,
        }
    }

    fn flow(&self, i: usize) -> Option<&FlowText> {
        self.flows.get(i)?.as_ref()
    }

    fn has(&self, task: Task) -> bool {
        match task {
            Task::Outline => self.outline.is_some(),
            Task::Flow(i) => self.flow(i).is_some(),
            _ => self.lesson(task).is_some(),
        }
    }

    fn put(&mut self, task: Task, answer: Answer) {
        match (task, answer) {
            (Task::Outline, Answer::Outline(o)) => {
                *self = Self {
                    version: PROMPT_VERSION.to_owned(),
                    outline: Some(*o),
                    ..Self::default()
                };
            }
            (Task::Flow(i), Answer::Flow(f)) => {
                self.flows.resize(self.flows.len().max(i + 1), None);
                self.flows[i] = Some(f);
            }
            (_, Answer::Lesson(l)) => {
                let slot = match task {
                    Task::Picture => &mut self.picture,
                    Task::Stack => &mut self.stack,
                    Task::Ideas => &mut self.ideas,
                    Task::Find => &mut self.find,
                    Task::Change => &mut self.change,
                    Task::Outline | Task::Flow(_) => return,
                };
                *slot = Some(l);
            }
            _ => {}
        }
    }

    /// Whether there is a chapter in it.
    pub fn has_chapters(&self) -> bool {
        let Some(outline) = &self.outline else {
            return false;
        };
        Task::chapters(outline).into_iter().any(|t| self.has(t))
    }
}

/// A checked answer.
#[derive(Debug, Clone)]
enum Answer {
    Outline(Box<Outline>),
    Lesson(Lesson),
    Flow(FlowText),
}

/// Why nothing was written.
#[derive(Debug, thiserror::Error)]
pub enum TrailError {
    /// The agent did not answer.
    #[error(transparent)]
    Agent(#[from] AgentError),
    /// Too little of both answers holds. The reasons come first to last.
    #[error("too little of the answer holds: {}", first(.0))]
    NothingHolds(Vec<String>),
}

fn first(faults: &[String]) -> &str {
    faults.first().map_or("it is empty", String::as_str)
}

/// What came of one request.
#[derive(Debug)]
pub struct Wrote {
    /// What was left out in the end, each with the reason.
    pub left_out: Vec<String>,
    /// Why the answer could not be put right, when the agent failed on it. What
    /// held of the first one was kept.
    pub not_mended: Option<AgentError>,
}

/// Writes a trail, one request after the other.
#[derive(Debug)]
pub struct Writer<'a> {
    material: Material<'a>,
    draft: Draft,
    /// Which part of the stack uses which, as Cairn finds it in the code.
    uses: Vec<Use>,
}

/// One part of the stack uses another.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Use {
    from: String,
    to: String,
    /// Whether the drawing has an arrow for it. Of two parts that use each other
    /// only one has, and none is drawn for what only the names in the code say.
    drawn: bool,
}

impl<'a> Writer<'a> {
    /// Goes on with `draft`, or begins when there is none or an older version of
    /// Cairn wrote it.
    pub fn new(material: Material<'a>, draft: Option<Draft>) -> Self {
        let draft = draft.filter(|d| d.version == PROMPT_VERSION);
        let mut writer = Self {
            material,
            draft: draft.unwrap_or_default(),
            uses: Vec::new(),
        };
        writer.read_uses();
        writer
    }

    /// What has been written so far.
    pub fn draft(&self) -> &Draft {
        &self.draft
    }

    /// The most requests for this trail, without those that send an answer back.
    /// How many there are is known once there is an outline.
    pub fn most_requests(&self) -> usize {
        TASKS + Limits::of(&crate::modules::of(self.material.atlas)).flows
    }

    /// The requests that are left. Before there is an outline only that one is
    /// known, and at most [`Writer::most_requests`] are made in all.
    pub fn todo(&self) -> Vec<Task> {
        let Some(outline) = &self.draft.outline else {
            return vec![Task::Outline];
        };
        Task::chapters(outline)
            .into_iter()
            .filter(|t| !self.draft.has(*t) && !self.draft.given_up.contains(t))
            // With no arrow between the parts there is nothing to tell.
            .filter(|t| *t != Task::Stack || self.uses.iter().any(|u| u.drawn))
            .collect()
    }

    /// What a request is about, for a person.
    pub fn title(&self, task: Task) -> String {
        match task {
            Task::Outline => "Outline".to_owned(),
            Task::Flow(i) => {
                let flows = self.draft.outline.as_ref().map(|o| &o.flows);
                let flow = flows.and_then(|f| f.get(i));
                flow.map_or_else(|| "Flow".to_owned(), |f| f.title.clone())
            }
            _ => file::chapter_title(task).to_owned(),
        }
    }

    /// What was written for `task`, in numbers.
    pub fn count(&self, task: Task) -> String {
        let count = |n: usize, noun: &str| match (n, noun) {
            (1, _) => format!("1 {noun}"),
            (_, "box") => format!("{n} boxes"),
            _ => format!("{n} {noun}s"),
        };
        let list = match task {
            Task::Outline => {
                let Some(o) = &self.draft.outline else {
                    return String::new();
                };
                [
                    count(o.boxes.len(), "box"),
                    count(o.parts.len(), "part"),
                    count(o.flows.len(), "flow"),
                    count(o.ideas.len(), "idea"),
                ]
                .to_vec()
            }
            Task::Flow(i) => {
                let Some(f) = self.draft.flow(i) else {
                    return String::new();
                };
                let questions = f.steps.iter().filter(|s| !s.question.is_empty());
                [
                    count(f.steps.len(), "step"),
                    count(f.ways.len(), "way"),
                    count(questions.count(), "question"),
                ]
                .to_vec()
            }
            _ => {
                let Some(l) = self.draft.lesson(task) else {
                    return String::new();
                };
                let questions = l.stops.iter().filter(|s| !s.question.is_empty());
                [
                    count(l.stops.len(), "stop"),
                    count(questions.count(), "question"),
                ]
                .to_vec()
            }
        };
        list.join(", ")
    }

    /// The trail file with what has been written so far.
    pub fn file(&self) -> String {
        text(&self.material.atlas.name, &self.draft)
    }

    /// The trail with that file, as Cairn reads it.
    pub fn trail(&self) -> Trail {
        self.material.code.trail(&self.file())
    }

    /// Asks `provider` for `task`, checks the answer against the code and sends
    /// it back once when something in it does not hold. `sent_back` hears of the
    /// problems before that. What still does not hold is left out, and the rest
    /// becomes part of the draft.
    pub async fn write(
        &mut self,
        provider: &dyn Provider,
        options: &BuildOptions,
        task: Task,
        sent_back: &mut dyn FnMut(&[String]),
    ) -> Result<Wrote, TrailError> {
        let ground = Ground::new(self.material.atlas);
        let empty = Outline::default();
        let outline = self.draft.outline.as_ref().unwrap_or(&empty);
        let ask = Ask {
            task,
            provider,
            options,
            material: &self.material,
            ground: &ground,
            outline,
            uses: &self.uses,
        };
        let raw = ask.send(None).await?;
        let mut best = ask.check(&raw);
        let mut not_mended = None;
        if !best.faults.is_empty() {
            sent_back(&best.faults);
            match ask.send(Some((&raw, &best.faults))).await {
                Ok(raw) => {
                    let second = ask.check(&raw);
                    if best.kept.is_none() || (second.kept.is_some() && second.worth >= best.worth)
                    {
                        best = second;
                    }
                }
                Err(e) if best.kept.is_none() => return Err(e.into()),
                Err(e) => not_mended = Some(e),
            }
        }
        let Some(answer) = best.kept else {
            if task != Task::Outline {
                self.draft.given_up.push(task);
            }
            return Err(TrailError::NothingHolds(best.faults));
        };
        self.draft.put(task, answer);
        if task == Task::Outline {
            self.read_uses();
        }
        Ok(Wrote {
            left_out: best.faults,
            not_mended,
        })
    }

    fn read_uses(&mut self) {
        self.uses = if self.draft.outline.is_some() {
            uses(&self.material, &self.draft)
        } else {
            Vec::new()
        };
    }
}

/// Which part of the stack uses which when the trail file holds `draft`. Not
/// every use has an arrow, but a question counts them all. So Cairn is asked for
/// the users of each part, in a chapter that is never saved.
fn uses(material: &Material<'_>, draft: &Draft) -> Vec<Use> {
    let parts = draft.outline.iter().flat_map(|o| &o.parts);
    let stops = parts.map(|p| {
        let question = json!({"kind": "part", "text": "?", "why": "?", "using": p.id});
        json!({"id": p.id, "title": "?", "question": question})
    });
    let stops: Vec<Value> = stops.collect();
    let file = file::file(&material.atlas.name, draft);
    let mut file = serde_json::to_value(&file).unwrap_or_default();
    file["chapters"] = json!([
        {"id": "users", "title": "?", "goal": "?", "stage": "stack", "stops": stops}
    ]);
    let trail = material.code.trail(&file.to_string());

    let drawn = trail.stack.into_iter().flat_map(|s| s.uses);
    let mut uses: Vec<Use> = drawn
        .map(|u| Use {
            from: u.from,
            to: u.to,
            drawn: true,
        })
        .collect();
    let asked = trail.chapters.into_iter().filter(|c| c.id == "users");
    for stop in asked.flat_map(|c| c.stops) {
        for from in stop.question.map(|q| q.parts).unwrap_or_default() {
            if !uses.iter().any(|u| u.from == from && u.to == stop.id) {
                uses.push(Use {
                    from,
                    to: stop.id.clone(),
                    drawn: false,
                });
            }
        }
    }
    uses
}

fn text(name: &str, draft: &Draft) -> String {
    let file = file::file(name, draft);
    let mut text = serde_json::to_string_pretty(&file).unwrap_or_default();
    text.push('\n');
    text
}

/// One request and all that it needs.
struct Ask<'a> {
    task: Task,
    provider: &'a dyn Provider,
    options: &'a BuildOptions,
    material: &'a Material<'a>,
    ground: &'a Ground<'a>,
    outline: &'a Outline,
    uses: &'a [Use],
}

impl Ask<'_> {
    /// Sends the request, with the earlier answer and its faults when there is
    /// one. An agent that takes less than [`ROOM`] is shown less.
    async fn send(&self, back: Option<(&Value, &[String])>) -> Result<Value, AgentError> {
        let limits = self.ground.limits();
        let system = prompt::system(self.task, limits, self.outline);
        let back = back.map_or_else(String::new, |(answer, faults)| {
            let faults = &faults[..faults.len().min(MAX_FAULTS)];
            let blocks = blocks::Blocks::sent_back(&answer.to_string(), faults);
            format!("{blocks}{}", prompt::SENT_BACK)
        });
        let send = |room: usize| {
            let blocks = prompt::user(
                self.task,
                self.material,
                self.ground,
                self.outline,
                self.uses,
                room,
            );
            let schema = prompt::schema(self.task, limits, self.outline);
            request(
                format!("{blocks}{back}"),
                schema,
                system.clone(),
                self.options,
            )
        };
        let answer = match self.provider.complete(send(ROOM)).await {
            Err(AgentError::InputTooLarge { limit, .. }) => {
                let taken = system.len() + back.len();
                let room = limit.saturating_sub(taken) / 10 * 8;
                self.provider.complete(send(room.min(ROOM))).await
            }
            answer => answer,
        };
        Ok(answer?.output)
    }

    fn check(&self, raw: &Value) -> Checked<Answer> {
        let check = Check::new(self.material, self.ground, self.outline, self.uses);
        let shape = prompt::shape(self.task);
        let checked = match (self.task, shape) {
            (_, Some(shape)) => read(raw, |l| {
                check.lesson(l, shape, most_stops(self.task, self.outline))
            })
            .map(Answer::Lesson),
            (Task::Outline, _) => {
                read(raw, |o| check.outline(o)).map(|o| Answer::Outline(Box::new(o)))
            }
            _ => read(raw, |f| check.flow(f)).map(Answer::Flow),
        };
        self.settle(checked)
    }

    /// Reads the file with the answer in it as Cairn will, and leaves out the
    /// stops that it still finds a problem in.
    fn settle(&self, mut checked: Checked<Answer>) -> Checked<Answer> {
        let outline = Answer::Outline(Box::new(self.outline.clone()));
        // What Cairn finds wrong with the outline alone. Reading the file takes a
        // while, so it is looked at only when there is a problem.
        let mut known: Option<Vec<TrailProblem>> = None;
        while let Some(answer) = checked.kept.take() {
            let problems = if self.task == Task::Outline {
                self.problems(&[(self.task, answer.clone())])
            } else {
                self.problems(&[
                    (Task::Outline, outline.clone()),
                    (self.task, answer.clone()),
                ])
            };
            let new = if problems.is_empty() || self.task == Task::Outline {
                problems.into_iter().next()
            } else {
                let known =
                    known.get_or_insert_with(|| self.problems(&[(Task::Outline, outline.clone())]));
                problems.into_iter().find(|p| !known.contains(p))
            };
            let Some(problem) = new else {
                checked.kept = Some(answer);
                break;
            };
            let fault = format!("{}: {}", problem.place, problem.message);
            checked.faults.push(fault);
            if self.task == Task::Outline {
                // Cairn leaves out what it cannot use of it.
                checked.kept = Some(answer);
                break;
            }
            checked.kept = without(self.task, self.outline, answer, &problem.place);
            checked.worth = checked.worth.saturating_sub(2);
        }
        checked
    }

    /// What Cairn finds wrong with a file that holds `answers`.
    fn problems(&self, answers: &[(Task, Answer)]) -> Vec<TrailProblem> {
        let mut draft = Draft::default();
        for (task, answer) in answers {
            draft.put(*task, answer.clone());
        }
        let file = text(&self.material.atlas.name, &draft);
        let mut problems = self.material.code.trail(&file).problems;
        problems.retain(|p| p.file == TRAIL_FILE);
        problems
    }
}

/// `answer` without the stop `id`, or `None` when that cannot be done.
fn without(task: Task, outline: &Outline, answer: Answer, id: &str) -> Option<Answer> {
    match answer {
        Answer::Lesson(mut l) => {
            let chapter = file::chapter_id(task);
            let at = file::stop_ids(chapter, &l).iter().position(|s| s == id)?;
            l.stops.remove(at);
            (l.stops.len() >= 2).then_some(Answer::Lesson(l))
        }
        // The question is all that a stop adds to its step.
        Answer::Flow(mut f) => {
            let Task::Flow(i) = task else { return None };
            let flow = &outline.flows.get(i)?.id;
            let mut asking = f.steps.iter_mut().filter(|s| !s.question.is_empty());
            let step = asking.find(|s| file::flow_stop_id(flow, &s.id) == id)?;
            step.question.clear();
            Some(Answer::Flow(f))
        }
        Answer::Outline(_) => None,
    }
}

impl<A> Checked<A> {
    fn map<B>(self, f: impl FnOnce(A) -> B) -> Checked<B> {
        Checked {
            kept: self.kept.map(f),
            faults: self.faults,
            worth: self.worth,
        }
    }
}

/// Reads `raw` as an `A` and checks it.
fn read<A: DeserializeOwned>(raw: &Value, check: impl FnOnce(A) -> Checked<A>) -> Checked<A> {
    match serde_json::from_value(raw.clone()) {
        Ok(answer) => check(answer),
        Err(e) => Checked {
            kept: None,
            faults: vec![format!("the answer does not match the schema: {e}")],
            worth: 0,
        },
    }
}

/// The longest id. That of a stop holds two of them and has room for 80
/// characters.
const MAX_SLUG: usize = 39;

/// `text` as an id: lower-case letters, digits and hyphens. `g-` begins the ids
/// that Cairn gives.
fn slug(text: &str) -> String {
    let id = crate::domain::slug(text);
    let id = id[..id.len().min(MAX_SLUG)].trim_end_matches('-');
    match id.strip_prefix("g-") {
        Some(rest) => format!("a-{rest}"),
        None => id.to_owned(),
    }
}
