//! A trail written by the developer's own agent, for `cairn trail write`.
//!
//! One request shows the agent which files there are, what is in them and who uses
//! whom, and asks for an [`Outline`](answer::Outline): the big picture, the parts,
//! and what the chapters are to be about. One request for each chapter follows
//! ([`Task`]), with the code that the outline names. No request asks for more than
//! one chapter, so each has room for the code it is about, and a failure costs one
//! chapter.
//!
//! A codebase that the first request cannot show is read in batches before it
//! ([`Task::Survey`]): what each module is for, and which flows begin there. Every
//! flow that was found gets a chapter, and every module is in a box and in a part,
//! whatever the size of the codebase. Requests that do not need each other's
//! answers are made side by side ([`Writer::write_all`]).
//!
//! Nothing an answer says about the code is taken on trust. Every place in it is
//! looked up through [`Code`], arrows of the big picture need a link of the graph
//! or a reason, and a question for a part gets its answer from the code. What
//! does not hold is sent back once, with the reasons, and then left out
//! ([`Ask::run`]). The file is read at the end as Cairn will read it, so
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
mod found;
mod ground;
mod prompt;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use cairn_agent::{AgentError, Provider};
use cairn_core::Span;
use cairn_core::atlas::Atlas;
use cairn_core::trail::{Anchor, Trail, TrailProblem};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use futures_util::StreamExt as _;
use futures_util::stream::FuturesUnordered;

pub use answer::Place;
pub use desk::{Desk, DeskError, Standing};

use answer::{FlowText, Kind, Lesson, Outline, Subject, SurveyText};
use check::{Check, Checked};
use found::{Batch, Found};
use ground::Ground;

use crate::domain::{BuildOptions, request};
use crate::modules::Module;
use crate::narration::SourceText;
use crate::progress::{Watch, count, some_of};

/// The version of the requests. Work that an older one began is not gone on
/// with.
pub const PROMPT_VERSION: &str = "trail-3";

/// The trail file that is written, in `.cairn/trail`.
pub const TRAIL_FILE: &str = "agent.json";

/// How many requests a trail takes beside those for its flows, without those
/// that send an answer back.
const TASKS: usize = 6;

/// About how many bytes of the repository one request shows.
const ROOM: usize = 100 * 1024;

/// The most flows and ideas that are noted of one batch of the files.
const MAX_FOUND_FLOWS: usize = 10;
const MAX_FOUND_IDEAS: usize = 4;

/// How many requests can fail, one after the other, before no more are made.
const MAX_FAILED: usize = 3;

/// How often a request that gets no answer is made.
const MAX_TRIES: usize = 2;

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
    /// Each is a request, and a chapter. Those found when the files were read come
    /// on top.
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
            flows: grow(5, 3, 20),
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
    /// The notes about the batch of files at this position, made before anything is
    /// planned.
    Survey(usize),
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
        let flows = |further: bool| {
            let flows = outline.flows.iter().enumerate();
            let flows = flows.filter(move |(_, f)| f.further == further);
            flows.map(|(i, _)| Task::Flow(i))
        };
        out.extend(flows(false));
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
        out.extend(flows(true));
        out
    }
}

/// What has been written so far.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Draft {
    /// The [`PROMPT_VERSION`] it was begun with.
    version: String,
    /// The notes about the files, each under the key of its [`Batch`]. Empty once
    /// there is an outline.
    notes: BTreeMap<String, SurveyText>,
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
            Task::Survey(_) | Task::Outline | Task::Flow(_) => None,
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
                    Task::Survey(_) | Task::Outline | Task::Flow(_) => return,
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
    Survey(SurveyText),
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
#[derive(Debug, Default)]
pub struct Wrote {
    /// What was sent back.
    pub sent_back: Vec<String>,
    /// What was left out in the end, each with the reason.
    pub left_out: Vec<String>,
    /// Why the answer could not be put right, when the agent failed on it. What
    /// held of the first one was kept.
    pub not_mended: Option<AgentError>,
}

/// A checked answer to a request, before it is part of the draft.
#[derive(Debug)]
struct Reply {
    task: Task,
    held: Result<(Answer, Wrote), TrailError>,
}

/// Writes a trail.
#[derive(Debug)]
pub struct Writer<'a> {
    material: Material<'a>,
    ground: Arc<Ground<'a>>,
    draft: Draft,
    /// What is read before there is an outline.
    batches: Vec<Batch>,
    /// Which part of the stack uses which, as Cairn finds it in the code.
    uses: Arc<Vec<Use>>,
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
        let draft = draft.unwrap_or_else(|| Draft {
            version: PROMPT_VERSION.to_owned(),
            ..Draft::default()
        });
        let ground = Arc::new(Ground::new(material.atlas));
        let batches = if draft.outline.is_some() {
            Vec::new()
        } else {
            Batch::all(&material, &ground)
        };
        let mut writer = Self {
            material,
            ground,
            draft,
            batches,
            uses: Arc::default(),
        };
        writer.read_uses();
        writer
    }

    /// What has been written so far.
    pub fn draft(&self) -> &Draft {
        &self.draft
    }

    /// In how many batches the files are read before the chapters are planned.
    pub fn batches(&self) -> usize {
        self.batches.len()
    }

    /// The most requests for this trail beside those that read the files, those for
    /// the flows found in them and those that send an answer back. How many there
    /// are is known once there is an outline.
    pub fn most_requests(&self) -> usize {
        TASKS + self.ground.limits().flows
    }

    /// The requests that can be made now: those that read the files, then the
    /// outline, and then the chapters.
    pub fn todo(&self) -> Vec<Task> {
        let Some(outline) = &self.draft.outline else {
            let batches = self.batches.iter().enumerate();
            let left = batches.filter(|(_, b)| !self.draft.notes.contains_key(&b.key));
            let left: Vec<Task> = left.map(|(i, _)| Task::Survey(i)).collect();
            return if left.is_empty() {
                vec![Task::Outline]
            } else {
                left
            };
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
            Task::Survey(i) => {
                let files = self.batches.get(i).map_or(&[][..], |b| &b.files);
                let modules = self.ground.modules_of(files);
                let names = modules.iter();
                let names = names.map(|&m| blocks::shown_path(&self.ground.modules()[m].path));
                format!("Reading {}", some_of(names))
            }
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
        self.counted(task).unwrap_or_default().join(", ")
    }

    fn counted(&self, task: Task) -> Option<Vec<String>> {
        Some(match task {
            Task::Survey(i) => {
                let n = self.draft.notes.get(&self.batches.get(i)?.key)?;
                vec![
                    count(n.modules.len(), "module"),
                    count(n.flows.len(), "flow"),
                    count(n.ideas.len(), "idea"),
                ]
            }
            Task::Outline => {
                let o = self.draft.outline.as_ref()?;
                let boxes = match o.boxes.len() {
                    1 => "1 box".to_owned(),
                    n => format!("{n} boxes"),
                };
                vec![
                    boxes,
                    count(o.parts.len(), "part"),
                    count(o.flows.len(), "flow"),
                    count(o.ideas.len(), "idea"),
                ]
            }
            Task::Flow(i) => {
                let f = self.draft.flow(i)?;
                let questions = f.steps.iter().filter(|s| !s.question.is_empty());
                vec![
                    count(f.steps.len(), "step"),
                    count(f.ways.len(), "way"),
                    count(questions.count(), "question"),
                ]
            }
            _ => {
                let l = self.draft.lesson(task)?;
                let questions = l.stops.iter().filter(|s| !s.question.is_empty());
                vec![
                    count(l.stops.len(), "stop"),
                    count(questions.count(), "question"),
                ]
            }
        })
    }

    /// The trail file with what has been written so far.
    pub fn file(&self) -> String {
        text(&self.material.atlas.name, &self.draft)
    }

    /// The trail with that file, as Cairn reads it.
    pub fn trail(&self) -> Trail {
        self.material.code.trail(&self.file())
    }

    /// Asks `provider` for `task` alone. What holds of the answer becomes part of
    /// the draft.
    pub async fn write(
        &mut self,
        provider: &dyn Provider,
        options: &BuildOptions,
        task: Task,
    ) -> Result<Wrote, TrailError> {
        let reply = self.ask(provider, options, task).run().await;
        self.apply(reply)
    }

    /// Makes all requests that are left, as many at a time as `options` allow, and
    /// says why it stopped when some are left. `keep` is called whenever there is
    /// more to keep.
    ///
    /// A request that got no answer is made once more when the others are done. No
    /// more are made at a usage limit, or when several in a row get no answer; those
    /// that run are waited for.
    pub async fn write_all<E>(
        &mut self,
        provider: &dyn Provider,
        options: &BuildOptions,
        watch: &dyn Watch,
        keep: &mut dyn FnMut(&Self) -> Result<(), E>,
    ) -> Result<Option<String>, E> {
        let mut running = FuturesUnordered::new();
        let mut asked: Vec<Task> = Vec::new();
        let mut tries: HashMap<Task, usize> = HashMap::new();
        let (mut ended, mut in_a_row, mut told) = (0, 0, 0);
        let mut stop: Option<String> = None;
        let mut unanswered = None;
        loop {
            let tried = |t: &Task| tries.get(t).copied().unwrap_or(0);
            let mut left = self.todo();
            left.retain(|t| !asked.contains(t) && tried(t) < MAX_TRIES);
            left.sort_by_key(tried);
            if stop.is_some() {
                left.clear();
            }
            // The outline comes after those that read the files.
            let plans = |t: &Task| *t == Task::Outline;
            let planned = self.draft.outline.is_some() || asked.iter().chain(&left).any(plans);
            let more = usize::from(!planned);
            let known = ended + running.len() + left.len() + more;
            if known != told && stop.is_none() {
                watch.known(known);
                told = known;
            }
            let room = options.at_once().saturating_sub(running.len());
            for task in left.into_iter().take(room) {
                watch.began(&self.title(task));
                asked.push(task);
                running.push(self.ask(provider, options, task).run());
            }
            let Some(reply) = running.next().await else {
                return Ok(stop.or(unanswered));
            };
            ended += 1;
            let task = reply.task;
            asked.retain(|t| *t != task);
            let name = self.title(task);
            match self.apply(reply) {
                Ok(wrote) => {
                    in_a_row = 0;
                    let mut outcome = self.count(task);
                    if !wrote.sent_back.is_empty() {
                        let things = count(wrote.sent_back.len(), "thing");
                        outcome.push_str(&format!("; {things} sent back"));
                    }
                    watch.ended(&name, &outcome, &wrote.left_out);
                    keep(self)?;
                    if let Some(e @ AgentError::LimitReached { .. }) = wrote.not_mended {
                        stop.get_or_insert(e.to_string());
                    }
                }
                Err(TrailError::Agent(AgentError::InputTooLarge { .. })) if self.halve(task) => {
                    watch.ended(
                        &name,
                        "too large for the agent, so it is read in halves",
                        &[],
                    );
                }
                Err(TrailError::Agent(AgentError::InputTooLarge { .. })) if self.skip(task) => {
                    watch.ended(&name, "too large for the agent, so it is left out", &[]);
                    keep(self)?;
                }
                Err(TrailError::NothingHolds(why)) if task != Task::Outline => {
                    watch.ended(&name, "left out, too little of it holds", &why);
                    keep(self)?;
                }
                Err(e) => {
                    in_a_row += 1;
                    let may_pass = matches!(&e, TrailError::Agent(e) if e.may_pass());
                    let too_large =
                        matches!(&e, TrailError::Agent(AgentError::InputTooLarge { .. }));
                    let n = tries.entry(task).or_insert(0);
                    *n = if may_pass { *n + 1 } else { MAX_TRIES };
                    let again = *n < MAX_TRIES;
                    // Without its notes nothing is planned, and without a plan there
                    // are no chapters.
                    let needed = matches!(task, Task::Outline | Task::Survey(_));
                    let then = if again {
                        ", so it is asked again later"
                    } else {
                        ""
                    };
                    watch.ended(&name, &format!("no answer ({e}){then}"), &[]);
                    if !(may_pass || too_large) || (needed && !again) || in_a_row >= MAX_FAILED {
                        stop.get_or_insert(e.to_string());
                    } else if !again {
                        unanswered = Some(e.to_string());
                    }
                }
            }
        }
    }

    /// The request for `task`, with all that it needs.
    fn ask<'p>(
        &self,
        provider: &'p dyn Provider,
        options: &'p BuildOptions,
        task: Task,
    ) -> Ask<'a, 'p> {
        let notes = self.batches.iter();
        let notes = notes.filter_map(|b| self.draft.notes.get(&b.key));
        Ask {
            task,
            provider,
            options,
            material: self.material,
            ground: Arc::clone(&self.ground),
            outline: self.draft.outline.clone().unwrap_or_default(),
            uses: Arc::clone(&self.uses),
            found: if task == Task::Outline {
                Found::of(notes)
            } else {
                Found::default()
            },
            files: match task {
                Task::Survey(i) => self.batches[i].files.clone(),
                _ => Vec::new(),
            },
        }
    }

    /// Makes what holds of `reply` part of the draft.
    fn apply(&mut self, reply: Reply) -> Result<Wrote, TrailError> {
        let task = reply.task;
        match reply.held {
            Ok((answer, wrote)) => {
                match (task, answer) {
                    (Task::Survey(i), Answer::Survey(notes)) => {
                        let key = self.batches[i].key.clone();
                        self.draft.notes.insert(key, notes);
                    }
                    (_, answer) => self.draft.put(task, answer),
                }
                if task == Task::Outline {
                    self.batches.clear();
                    self.read_uses();
                }
                Ok(wrote)
            }
            Err(e) => {
                if let TrailError::NothingHolds(_) = e {
                    match task {
                        Task::Outline => {}
                        // There is nothing to say about it.
                        Task::Survey(i) => {
                            let key = self.batches[i].key.clone();
                            self.draft.notes.insert(key, SurveyText::default());
                        }
                        _ => self.draft.given_up.push(task),
                    }
                }
                Err(e)
            }
        }
    }

    /// Cuts the batch that `task` reads in two. `false` when that cannot be done.
    fn halve(&mut self, task: Task) -> bool {
        let Task::Survey(i) = task else { return false };
        let Some([a, b]) = self.batches[i].halves(&self.material, &self.ground) else {
            return false;
        };
        self.batches[i] = a;
        self.batches.push(b);
        true
    }

    /// Notes nothing of the file that `task` reads, which the agent cannot take.
    /// `false` when `task` reads none.
    fn skip(&mut self, task: Task) -> bool {
        let Task::Survey(i) = task else { return false };
        let key = self.batches[i].key.clone();
        self.draft.notes.insert(key, SurveyText::default());
        true
    }

    fn read_uses(&mut self) {
        self.uses = Arc::new(if self.draft.outline.is_some() {
            uses(&self.material, &self.draft)
        } else {
            Vec::new()
        });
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

/// One request and all that it needs. It borrows nothing from the [`Writer`], so
/// that several can run while the answers to others are put into the draft.
struct Ask<'a, 'p> {
    task: Task,
    provider: &'p dyn Provider,
    options: &'p BuildOptions,
    material: Material<'a>,
    ground: Arc<Ground<'a>>,
    outline: Outline,
    uses: Arc<Vec<Use>>,
    /// What was found in the files, for who plans the chapters.
    found: Found,
    /// The files that a [`Task::Survey`] reads.
    files: Vec<usize>,
}

impl Ask<'_, '_> {
    /// Makes the request, checks the answer against the code and sends it back once
    /// when something in it does not hold. What still does not hold is left out.
    async fn run(self) -> Reply {
        Reply {
            task: self.task,
            held: self.held().await,
        }
    }

    async fn held(&self) -> Result<(Answer, Wrote), TrailError> {
        let raw = self.send(None).await?;
        let mut best = self.check(&raw);
        let mut wrote = Wrote::default();
        if !best.faults.is_empty() || !best.wishes.is_empty() {
            let wishes = best.wishes.iter();
            wrote.sent_back = wishes.chain(&best.faults).cloned().collect();
            match self.send(Some((&raw, &wrote.sent_back))).await {
                Ok(raw) => {
                    let second = self.check(&raw);
                    if best.kept.is_none() || (second.kept.is_some() && second.worth >= best.worth)
                    {
                        best = second;
                    }
                }
                Err(e) if best.kept.is_none() => return Err(e.into()),
                Err(e) => wrote.not_mended = Some(e),
            }
        }
        let Some(answer) = best.kept else {
            return Err(TrailError::NothingHolds(best.faults));
        };
        wrote.left_out = best.faults;
        Ok((answer, wrote))
    }

    /// Sends the request, with the earlier answer and its faults when there is
    /// one. An agent that takes less than [`ROOM`] is shown less, but for several files
    /// that are to be read: these go to it in two halves ([`Writer::halve`]).
    async fn send(&self, back: Option<(&Value, &[String])>) -> Result<Value, AgentError> {
        let limits = self.ground.limits();
        let system = prompt::system(self.task, limits, &self.outline);
        let back = back.map_or_else(String::new, |(answer, faults)| {
            let faults = &faults[..faults.len().min(MAX_FAULTS)];
            let blocks = blocks::Blocks::sent_back(&answer.to_string(), faults);
            format!("{blocks}{}", prompt::SENT_BACK)
        });
        let send = |room: usize| {
            let (blocks, modules) = if let Task::Survey(_) = self.task {
                let blocks = prompt::batch(&self.material, &self.ground, &self.files, room);
                (blocks, self.ground.modules_of(&self.files).len())
            } else {
                let blocks = prompt::user(
                    self.task,
                    &self.material,
                    &self.ground,
                    &self.outline,
                    &self.uses,
                    &self.found,
                    room,
                );
                (blocks, self.ground.modules().len())
            };
            let schema = prompt::schema(self.task, limits, &self.outline, modules);
            request(
                format!("{blocks}{back}"),
                schema,
                system.clone(),
                self.options,
            )
        };
        let answer = match self.provider.complete(send(ROOM)).await {
            Err(AgentError::InputTooLarge { limit, .. })
                if !matches!(self.task, Task::Survey(_)) || self.files.len() == 1 =>
            {
                let taken = system.len() + back.len();
                let room = limit.saturating_sub(taken) / 10 * 8;
                self.provider.complete(send(room.min(ROOM))).await
            }
            answer => answer,
        };
        Ok(answer?.output)
    }

    fn check(&self, raw: &Value) -> Checked<Answer> {
        let check = Check::new(&self.material, &self.ground, &self.outline, &self.uses);
        if let Task::Survey(_) = self.task {
            let modules = self.ground.modules_of(&self.files);
            let modules = modules
                .iter()
                .map(|&m| self.ground.modules()[m].path.as_str());
            let modules: Vec<&str> = modules.collect();
            // The trail file has nothing of it yet.
            return read(raw, |s| check.survey(s, &modules)).map(Answer::Survey);
        }
        let shape = prompt::shape(self.task);
        let checked = match (self.task, shape) {
            (_, Some(shape)) => read(raw, |l| {
                check.lesson(l, shape, most_stops(self.task, &self.outline))
            })
            .map(Answer::Lesson),
            (Task::Outline, _) => {
                read(raw, |o| check.outline(o, &self.found)).map(|o| Answer::Outline(Box::new(o)))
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
            checked.kept = without(self.task, &self.outline, answer, &problem.place);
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
        Answer::Survey(_) | Answer::Outline(_) => None,
    }
}

impl<A> Checked<A> {
    fn map<B>(self, f: impl FnOnce(A) -> B) -> Checked<B> {
        Checked {
            kept: self.kept.map(f),
            faults: self.faults,
            wishes: self.wishes,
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
            wishes: Vec::new(),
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
