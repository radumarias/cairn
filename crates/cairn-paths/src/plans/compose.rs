//! A plan file and the generated paths, composed into a [`Path`] of kind
//! [`PathKind::Plan`].

use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::{self, Write as _};

use cairn_core::{
    HierarchyId, HierarchyItem, HierarchyLevel, NarrationSlot, NodeId, Path, PathKind, PlanProblem,
    PlanProblemKind, SlotKind, SourceSpan, Span, Step, StepId,
};

use super::parse::{Entry, Include, IncludeEntry, OwnStep, PlanError, PlanFile, Reason, Text};
use super::read::PlanInput;
use super::resolve::{self, Candidate, Resolved};
use super::{placeholder_id, plan_id, plan_step_id};
use crate::generators::follow_request::FOLLOW_REQUEST_ID;
use crate::generators::{
    CORE_ABSTRACTIONS_ID, Curriculum, MAX_STEP_MINUTES, ORIENTATION_ID, area_deep_dive_id,
    deep_dive_step_id, in_repo_id, minutes_for_lines, unit_source,
};
use crate::progress::{Nodes, step_hash};

/// How many places [`Diagnostic::elsewhere`] lists at most, and how many
/// candidates the message of an ambiguous name names.
const MAX_ELSEWHERE: usize = 10;

/// Words of a note read in a minute.
const NOTE_WORDS_PER_MINUTE: usize = 200;

/// The title of a plan that has no name to go by.
const PLACEHOLDER_TITLE: &str = "A plan that could not be read";

/// The title of the notice about the plan directory as a whole.
const DIRECTORY_TITLE: &str = "Plans that could not be read";

/// The title of the notice about the plan files left unread.
const UNREAD_TITLE: &str = "Plan files that were not read";

/// Composes plans over one curriculum and the paths it generated.
pub struct Composer<'c, 'a> {
    c: &'c Curriculum<'a>,
    generated: &'c [Path],
    /// Every symbol of the graph by each key of its own label, with its
    /// file, built the first time a name is looked for elsewhere.
    by_name: OnceCell<ByName<'a>>,
}

type ByName<'a> = HashMap<String, Vec<(&'a str, Candidate<'a>)>>;

impl fmt::Debug for Composer<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Composer")
            .field("generated", &self.generated.len())
            .finish_non_exhaustive()
    }
}

/// One plan, composed: the path, and for each of its problems where in the
/// plan file it comes from.
#[derive(Debug, Clone, PartialEq)]
pub struct ComposedPlan {
    /// The plan file, as [`PlanInput::file`] gives it.
    pub file: String,
    /// The plan's name; `None` for a placeholder.
    pub name: Option<String>,
    /// The path of kind `plan`.
    pub path: Path,
    /// One for each of `path.problems`, in the same order.
    pub diagnostics: Vec<Diagnostic>,
    /// What `cairn plan check` remarks on without failing.
    pub remarks: Vec<Remark>,
}

/// Where a problem of a plan comes from, for `cairn plan check`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Diagnostic {
    /// The line of the plan file, from 1, when the problem is at one.
    pub line: Option<u32>,
    /// For a `file` or `symbol` not found: where the graph has the same name.
    pub elsewhere: Vec<Elsewhere>,
    /// For an unreadable plan, the reason: the problem's message without the
    /// line it starts with, for a printer that puts `line` before it.
    pub reason: Option<Reason>,
}

/// A place in the graph that has the name a plan was looking for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Elsewhere {
    /// The file, relative to the repository root.
    pub file: String,
    /// The symbol's name as a plan would write it; `None` for a file.
    pub symbol: Option<String>,
    /// The symbol's first line, when known.
    pub line: Option<u32>,
}

/// Something worth saying about a plan that is not a problem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remark {
    /// The line of the plan file, from 1.
    pub line: u32,
    /// What to say, as plain text. It may quote the plan.
    pub message: String,
}

/// What `cairn plan pin` would write for one own step with a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    /// The step's `id` in the plan file.
    pub id: String,
    /// The step's id in the path.
    pub step: StepId,
    /// The line the step's entry starts on.
    pub line: u32,
    /// The `content_hash` the file holds now.
    pub pinned: Option<String>,
    /// The hash to write, or why there is none.
    pub hash: Result<String, Unpinnable>,
}

impl Pin {
    /// Whether the step is pinned to a hash that is no longer its hash.
    pub fn is_outdated(&self) -> bool {
        matches!((&self.pinned, &self.hash), (Some(p), Ok(h)) if p != h)
    }
}

/// Why a step with a note cannot be pinned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unpinnable {
    /// Its file or symbol was not found.
    TargetMissing,
    /// Its code has no hash: it is a note alone, or its nodes are not
    /// enriched.
    NoHash,
}

/// What became of one own step.
struct OwnOutcome {
    index: usize,
    target_missing: bool,
}

/// A path being built.
#[derive(Default)]
struct Builder {
    steps: Vec<Step>,
    ids: HashSet<StepId>,
    problems: Vec<PlanProblem>,
    diagnostics: Vec<Diagnostic>,
    remarks: Vec<Remark>,
}

impl Builder {
    fn problem(
        &mut self,
        kind: PlanProblemKind,
        step: Option<&StepId>,
        message: String,
        at: Diagnostic,
    ) {
        self.problems.push(PlanProblem {
            kind,
            step: step.cloned(),
            message,
        });
        self.diagnostics.push(at);
    }

    fn missing(&mut self, step: Option<&StepId>, message: String, at: Diagnostic) {
        self.problem(PlanProblemKind::TargetMissing, step, message, at);
    }
}

fn at(line: u32) -> Diagnostic {
    Diagnostic {
        line: Some(line),
        ..Diagnostic::default()
    }
}

impl<'c, 'a> Composer<'c, 'a> {
    /// A composer over `curriculum` and `generated`, the paths
    /// [`Curriculum::paths`] gave for it. An included path is taken from
    /// `generated` as it is, so give the paths the plans are served beside.
    pub fn new(curriculum: &'c Curriculum<'a>, generated: &'c [Path]) -> Self {
        Self {
            c: curriculum,
            generated,
            by_name: OnceCell::new(),
        }
    }

    /// Every plan [`read_plans`](super::read_plans) found, composed, in its
    /// order. A plan with no name gets the next placeholder id.
    pub fn compose_all(&self, inputs: &[PlanInput]) -> Vec<ComposedPlan> {
        let mut placeholders = 0;
        inputs
            .iter()
            .map(|input| {
                let id = match &input.name {
                    Some(name) => plan_id(name),
                    None => {
                        placeholders += 1;
                        placeholder_id(placeholders)
                    }
                };
                let error = match (&input.name, &input.plan) {
                    (Some(name), Ok(plan)) => return self.compose(&input.file, name, plan),
                    (_, Err(e)) => *e,
                    // A plan is read only under a name; a caller that built
                    // one without gets what a bad name gets.
                    (None, Ok(_)) => PlanError::whole(Reason::BadName),
                };
                ComposedPlan {
                    file: input.file.clone(),
                    name: input.name.clone(),
                    path: Path {
                        id,
                        kind: PathKind::Plan,
                        title: input
                            .name
                            .clone()
                            .unwrap_or_else(|| placeholder_title(error.reason).to_owned()),
                        steps: Vec::new(),
                        problems: vec![PlanProblem {
                            kind: PlanProblemKind::Unreadable,
                            step: None,
                            message: error.to_string(),
                        }],
                    },
                    diagnostics: vec![Diagnostic {
                        line: error.line,
                        elsewhere: Vec::new(),
                        reason: Some(error.reason),
                    }],
                    remarks: Vec::new(),
                }
            })
            .collect()
    }

    /// The plan named `name`, read from `file`, composed.
    pub fn compose(&self, file: &str, name: &str, plan: &PlanFile) -> ComposedPlan {
        self.build(file, name, plan).0
    }

    /// For each own step of the plan with a note, the hash `cairn plan pin`
    /// would write, in the order of the file.
    pub fn pin(&self, name: &str, plan: &PlanFile) -> Vec<Pin> {
        let (composed, outcomes) = self.build("", name, plan);
        plan.entries
            .iter()
            .filter_map(|e| match e {
                Entry::Own(own) => Some(own),
                Entry::Include(_) => None,
            })
            .zip(outcomes)
            .filter(|(own, _)| own.note.is_some())
            .filter_map(|(own, outcome)| Some((own, outcome?)))
            .map(|(own, outcome)| {
                let step = &composed.path.steps[outcome.index];
                let hash = if outcome.target_missing {
                    Err(Unpinnable::TargetMissing)
                } else {
                    self.hash(step).ok_or(Unpinnable::NoHash)
                };
                Pin {
                    id: own.id.clone(),
                    step: step.id.clone(),
                    line: own.line,
                    pinned: own.content_hash.clone(),
                    hash,
                }
            })
            .collect()
    }

    fn build(
        &self,
        file: &str,
        name: &str,
        plan: &PlanFile,
    ) -> (ComposedPlan, Vec<Option<OwnOutcome>>) {
        let mut b = Builder::default();
        let mut outcomes = Vec::new();
        for entry in &plan.entries {
            match entry {
                Entry::Include(inc) => self.include(inc, &mut b),
                Entry::Own(own) => outcomes.push(self.own(name, own, &mut b)),
            }
        }
        let composed = ComposedPlan {
            file: file.to_owned(),
            name: Some(name.to_owned()),
            path: Path {
                id: plan_id(name),
                kind: PathKind::Plan,
                title: plan.title.clone(),
                steps: b.steps,
                problems: b.problems,
            },
            diagnostics: b.diagnostics,
            remarks: b.remarks,
        };
        (composed, outcomes)
    }

    /// The hash of a step, as `progress::step_hash` gives it over the
    /// curriculum's nodes: it looks up only the focus.
    fn hash(&self, step: &Step) -> Option<String> {
        let nodes: Nodes = step
            .focus
            .iter()
            .filter_map(|id| Some((id.clone(), self.c.node(id)?.clone())))
            .collect();
        step_hash(step, &nodes)
    }

    fn include(&self, inc: &IncludeEntry, b: &mut Builder) {
        let id = match inc.include {
            Include::Orientation => self.path_id(inc, ORIENTATION_ID, b),
            Include::CoreAbstractions => self.path_id(inc, CORE_ABSTRACTIONS_ID, b),
            Include::FollowRequest => self.path_id(inc, FOLLOW_REQUEST_ID, b),
            Include::AreaDeepDive => self.deep_dive_of(inc, b),
        };
        let Some(id) = id else { return };
        let Some(path) = self.generated.iter().find(|p| p.id.as_str() == id) else {
            let mut message = match inc.include {
                Include::Orientation => "there is no Orientation path for this code".to_owned(),
                Include::CoreAbstractions => {
                    "there is no Core abstractions path for this code".to_owned()
                }
                Include::FollowRequest => {
                    "there is no Follow a request path: no entry point was found".to_owned()
                }
                Include::AreaDeepDive => format!(
                    "the area that holds `{}` has no deep dive",
                    inc.file.as_ref().map_or("", |f| f.text.as_str())
                ),
            };
            if let Some(repo) = &inc.repo {
                let _ = write!(message, " in `{repo}`");
                if !self.c.tree().is_system() {
                    message.push_str(": this is one repository, not a system");
                }
            }
            b.missing(None, message, at(inc.line));
            return;
        };
        if let (Include::AreaDeepDive, Some(file)) = (inc.include, &inc.file)
            && let Some(item) =
                resolve::normalise(&file.text).and_then(|p| resolve::file_item(self.c, &p))
        {
            let step = deep_dive_step_id(&item.id);
            let step = StepId::new(match self.repo_name_of(&item.id) {
                Some(repo) => in_repo_id(repo, &step),
                None => step,
            });
            if !path.steps.iter().any(|s| s.id == step) {
                b.remarks.push(Remark {
                    line: file.line,
                    message: format!(
                        "the deep dive of the area that holds `{}` leaves that file out; \
                         a step of its own shows it for certain",
                        file.text
                    ),
                });
            }
        }
        for step in &path.steps {
            if b.ids.insert(step.id.clone()) {
                b.steps.push(step.clone());
            }
        }
    }

    /// The name of the repository of a system that holds the item `id`.
    fn repo_name_of(&self, id: &HierarchyId) -> Option<&'a str> {
        let repo = self.c.tree().repo_of(id)?;
        self.c.repo_name(Some(&repo.id))
    }

    /// The id of the generated path an `include` names. `base` is the id the
    /// generator has for one repository. `<repo>/<generator>` names the
    /// repository's path ([`in_repo_id`]). A bare name in a system is the
    /// system's own path where there is one (Orientation), else the one
    /// repository that has it; where several do, it is ambiguous and `None`
    /// is returned after recording the qualified names to choose from.
    fn path_id(&self, inc: &IncludeEntry, base: &str, b: &mut Builder) -> Option<String> {
        if let Some(repo) = &inc.repo {
            return Some(in_repo_id(repo, base));
        }
        if !self.c.tree().is_system() || self.generated.iter().any(|p| p.id.as_str() == base) {
            return Some(base.to_owned());
        }
        let mut have: Vec<String> = self
            .c
            .tree()
            .repos()
            .into_iter()
            .map(|r| in_repo_id(&r.label, base))
            .filter(|id| self.generated.iter().any(|p| p.id.as_str() == id))
            .collect();
        have.sort();
        match have.len() {
            0 => Some(base.to_owned()),
            1 => have.pop(),
            n => {
                let shown: Vec<String> = have
                    .iter()
                    .take(MAX_ELSEWHERE)
                    .map(|id| format!("`{id}`"))
                    .collect();
                let more = if n > MAX_ELSEWHERE { ", ..." } else { "" };
                b.missing(
                    None,
                    format!(
                        "`{base}` is in more than one repository; name one: {}{more}",
                        shown.join(", ")
                    ),
                    at(inc.line),
                );
                None
            }
        }
    }

    /// The id of the deep dive the entry names, or `None` after recording why
    /// there is none.
    fn deep_dive_of(&self, inc: &IncludeEntry, b: &mut Builder) -> Option<String> {
        let Some(file) = inc.file.as_ref() else {
            // `parse` refuses this; a plan built by hand can still hold it.
            b.missing(None, Reason::DeepDiveNeedsFile.to_string(), at(inc.line));
            return None;
        };
        let Some(item) = self.file_item(file) else {
            b.missing(
                None,
                format!("`{}` is named by no node of the graph", file.text),
                Diagnostic {
                    line: Some(file.line),
                    elsewhere: self.files_named_like(&file.text),
                    reason: None,
                },
            );
            return None;
        };
        let tree = self.c.tree();
        let area = item
            .node
            .iter()
            .chain(tree.nodes_under(&item.id))
            .find_map(|n| self.c.areas().area_of(n));
        // In a system the deep dive is named after the area's repository,
        // and a plan that names another one has the wrong file.
        let repo = area.and_then(|a| self.c.repo_name(self.c.areas().repo_of(&a.id)));
        if let Some(want) = &inc.repo
            && area.is_some()
            && repo != Some(want.as_str())
        {
            let message = match repo {
                Some(have) => format!("`{}` lies in `{have}`, not in `{want}`", file.text),
                None => format!("`{}`: this is one repository, not a system", file.text),
            };
            b.missing(None, message, at(file.line));
            return None;
        }
        match area {
            Some(area) => Some(match repo {
                Some(repo) => in_repo_id(repo, &area_deep_dive_id(&area.id)),
                None => area_deep_dive_id(&area.id),
            }),
            None => {
                b.missing(
                    None,
                    format!("`{}` lies in no area", file.text),
                    at(file.line),
                );
                None
            }
        }
    }

    fn file_item(&self, file: &Text) -> Option<&'a HierarchyItem> {
        resolve::normalise(&file.text).and_then(|p| resolve::file_item(self.c, &p))
    }

    fn own(&self, name: &str, own: &OwnStep, b: &mut Builder) -> Option<OwnOutcome> {
        let id = plan_step_id(name, &own.id);
        if b.ids.contains(&id) {
            // `parse` refuses a repeated `id`; in a plan built by hand the
            // first step stays, as for any step two entries yield.
            return None;
        }
        let mut target_missing = false;
        let mut step = match &own.file {
            None => note_step(&id, own),
            Some(file) => match self.file_item(file) {
                None => {
                    target_missing = true;
                    // The symbol, where the plan names one, says more than a
                    // file of the same name.
                    let mut elsewhere = own
                        .symbol
                        .as_ref()
                        .map(|s| self.symbols_named(&s.text, None))
                        .unwrap_or_default();
                    elsewhere.extend(self.files_named_like(&file.text));
                    elsewhere.truncate(MAX_ELSEWHERE);
                    b.missing(
                        Some(&id),
                        format!("`{}` is named by no node of the graph", file.text),
                        Diagnostic {
                            line: Some(file.line),
                            elsewhere,
                            reason: None,
                        },
                    );
                    let mut step = note_step(&id, own);
                    step.title = own.title.clone().unwrap_or_else(|| file.text.clone());
                    step
                }
                Some(item) => match &own.symbol {
                    None => self.file_step(&id, own, item),
                    Some(symbol) => match self.symbol_step(&id, own, item, symbol) {
                        Ok(step) => step,
                        Err((message, diagnostic)) => {
                            target_missing = true;
                            b.missing(Some(&id), message, diagnostic);
                            self.file_step(&id, own, item)
                        }
                    },
                },
            },
        };
        step.note = own.note.clone();
        if !target_missing
            && own.note.is_some()
            && let Some(pinned) = &own.content_hash
            && let Some(now) = self.hash(&step)
            && *pinned != now
        {
            b.problem(
                PlanProblemKind::NoteOutdated,
                Some(&id),
                "this note was written for an earlier version of this code".to_owned(),
                at(own.line),
            );
        }
        if !step.focus.is_empty() || step.source.is_some() {
            step.minutes = (step.minutes + note_minutes(own)).min(MAX_STEP_MINUTES);
        }
        b.ids.insert(id);
        b.steps.push(step);
        Some(OwnOutcome {
            index: b.steps.len() - 1,
            target_missing,
        })
    }

    /// A step that shows a whole file: the file node alone as focus, or, for
    /// a file with no node of its own, its nodes that no other node of it
    /// holds.
    fn file_step(&self, id: &StepId, own: &OwnStep, item: &HierarchyItem) -> Step {
        let tree = self.c.tree();
        let own_node = item.node.clone().filter(|n| self.c.node(n).is_some());
        let focus: Vec<NodeId> = match &own_node {
            Some(n) => vec![n.clone()],
            None => {
                let mut top: Vec<(u32, NodeId)> = tree
                    .children(&item.id)
                    .into_iter()
                    .filter(|i| i.level == HierarchyLevel::Symbol)
                    .filter_map(|i| {
                        let node = self.c.node(i.node.as_ref()?)?;
                        Some((node.span.map_or(u32::MAX, |s| s.start), node.id.clone()))
                    })
                    .collect();
                top.sort();
                top.into_iter().map(|(_, n)| n).collect()
            }
        };
        let nodes: Vec<_> = tree
            .nodes_under(&item.id)
            .into_iter()
            .filter_map(|n| self.c.node(n))
            .collect();
        let source = nodes.iter().find_map(|n| n.file.clone()).map(|file| {
            let last = nodes
                .iter()
                .filter_map(|n| n.span)
                .map(|s| s.end.max(s.start).max(1))
                .max()
                .unwrap_or(1);
            let end = self.c.file_lines(&file).unwrap_or(last).max(1);
            SourceSpan {
                file,
                span: Span { start: 1, end },
            }
        });
        let slot = match &own_node {
            Some(n) => NarrationSlot {
                kind: SlotKind::Node,
                id: n.to_string(),
            },
            None => NarrationSlot {
                kind: SlotKind::Step,
                id: id.to_string(),
            },
        };
        Step {
            id: id.clone(),
            title: own
                .title
                .clone()
                .unwrap_or_else(|| resolve::item_path(item).to_owned()),
            minutes: minutes_for_lines(source.as_ref().map_or(1, |s| s.span.end)),
            focus,
            source,
            slot,
            checkpoint: None,
            note: None,
        }
    }

    /// A step that shows a symbol, or why it cannot.
    fn symbol_step(
        &self,
        id: &StepId,
        own: &OwnStep,
        item: &HierarchyItem,
        symbol: &Text,
    ) -> Result<Step, (String, Diagnostic)> {
        let path = resolve::item_path(item);
        let not_found = || {
            (
                format!("`{}` was not found in {path}", symbol.text),
                Diagnostic {
                    line: Some(symbol.line),
                    elsewhere: self.symbols_named(&symbol.text, Some(path)),
                    reason: None,
                },
            )
        };
        let parts = resolve::parts(&symbol.text).ok_or_else(not_found)?;
        let candidates = resolve::symbols(self.c, item);
        let (focus, label): (Vec<NodeId>, String) = match resolve::resolve(&candidates, &parts) {
            Resolved::Found(found) => (
                found.iter().map(|c| c.node.clone()).collect(),
                found[0].name(),
            ),
            Resolved::NotFound => return Err(not_found()),
            Resolved::Ambiguous(found) => {
                let mut list: Vec<String> =
                    found.iter().take(MAX_ELSEWHERE).map(describe).collect();
                if found.len() > MAX_ELSEWHERE {
                    list.push(format!("and {} more", found.len() - MAX_ELSEWHERE));
                }
                return Err((
                    format!(
                        "`{}` in {path} is ambiguous: {}",
                        symbol.text,
                        list.join(", ")
                    ),
                    at(symbol.line),
                ));
            }
        };
        let tree = self.c.tree();
        let mut source: Option<SourceSpan> = None;
        for n in &focus {
            let (Some(node), Some(unit)) = (self.c.node(n), tree.item_of_node(n)) else {
                continue;
            };
            let Some(s) = unit_source(self.c, &unit.id, node) else {
                continue;
            };
            match &mut source {
                None => source = Some(s),
                Some(t) if t.file == s.file => {
                    t.span.start = t.span.start.min(s.span.start);
                    t.span.end = t.span.end.max(s.span.end);
                }
                Some(_) => {}
            }
        }
        let lines = source.as_ref().map_or(1, |s| s.span.end - s.span.start + 1);
        Ok(Step {
            id: id.clone(),
            title: own.title.clone().unwrap_or(label),
            slot: NarrationSlot {
                kind: SlotKind::Node,
                id: focus[0].to_string(),
            },
            focus,
            source,
            checkpoint: None,
            minutes: minutes_for_lines(lines),
            note: None,
        })
    }

    /// Files of the graph whose name is the last segment of `file`.
    fn files_named_like(&self, file: &str) -> Vec<Elsewhere> {
        let Some(base) = file.rsplit(['/', '\\']).find(|s| !s.is_empty()) else {
            return Vec::new();
        };
        resolve::files(self.c)
            .filter(|i| i.label == base)
            .take(MAX_ELSEWHERE)
            .map(|i| Elsewhere {
                file: resolve::item_path(i).to_owned(),
                symbol: None,
                line: None,
            })
            .collect()
    }

    /// Symbols of the graph, outside `except`, whose chain ends in `symbol`.
    fn symbols_named(&self, symbol: &str, except: Option<&str>) -> Vec<Elsewhere> {
        let Some(parts) = resolve::parts(symbol) else {
            return Vec::new();
        };
        let by_name = self.by_name.get_or_init(|| {
            let mut map: ByName<'a> = HashMap::new();
            for file in resolve::files(self.c) {
                let path = resolve::item_path(file);
                for cand in resolve::symbols(self.c, file) {
                    let last = cand.chain.last().copied().unwrap_or_default();
                    for key in cairn_enrich::match_keys(last) {
                        map.entry(key).or_default().push((path, cand.clone()));
                    }
                }
            }
            map
        });
        let last = parts.last().map(String::as_str).unwrap_or_default();
        // Only a symbol whose own label answers to the last part can match.
        let mut files: BTreeMap<&str, Vec<Candidate<'a>>> = BTreeMap::new();
        for (path, cand) in by_name.get(last).into_iter().flatten() {
            if Some(*path) != except {
                files.entry(path).or_default().push(cand.clone());
            }
        }
        let mut out = Vec::new();
        for (path, candidates) in files {
            let found = match resolve::resolve(&candidates, &parts) {
                Resolved::Found(mut found) => {
                    found.truncate(1);
                    found
                }
                Resolved::Ambiguous(found) => found,
                Resolved::NotFound => Vec::new(),
            };
            out.extend(found.iter().map(|c| Elsewhere {
                file: path.to_owned(),
                symbol: Some(c.name()),
                line: c.line,
            }));
        }
        out.truncate(MAX_ELSEWHERE);
        out
    }
}

/// A candidate of an ambiguous name: its name and its line.
fn describe(c: &Candidate<'_>) -> String {
    match c.line {
        Some(line) => format!("{} (line {line})", c.name()),
        None => c.name(),
    }
}

/// The title of a plan that has no name to go by: what the notice is about.
fn placeholder_title(reason: Reason) -> &'static str {
    match reason {
        Reason::TooManyFiles(_) => UNREAD_TITLE,
        Reason::LinkedDir | Reason::NotADir | Reason::DirUnreadable | Reason::DirTooLarge => {
            DIRECTORY_TITLE
        }
        _ => PLACEHOLDER_TITLE,
    }
}

/// The whole minutes it takes to read a step's note.
fn note_minutes(own: &OwnStep) -> u32 {
    let words = own
        .note
        .as_deref()
        .map_or(0, |n| n.split_whitespace().count());
    u32::try_from(words / NOTE_WORDS_PER_MINUTE).unwrap_or(MAX_STEP_MINUTES)
}

/// A step with no code: the note alone.
fn note_step(id: &StepId, own: &OwnStep) -> Step {
    Step {
        id: id.clone(),
        title: own.title.clone().unwrap_or_else(|| own.id.clone()),
        focus: Vec::new(),
        source: None,
        slot: NarrationSlot {
            kind: SlotKind::Step,
            id: id.to_string(),
        },
        checkpoint: None,
        minutes: (1 + note_minutes(own)).min(MAX_STEP_MINUTES),
        note: None,
    }
}
