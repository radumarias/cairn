//! Follow a request: from where execution starts, one readable call chain.
//!
//! ```no_run
//! # use cairn_paths::{areas::Areas, generators::Curriculum, hierarchy::Hierarchy};
//! let graph = cairn_graph::load::load_graph(std::path::Path::new("repo/graphify-out"))?;
//! let tree = Hierarchy::build(&graph, Some(std::path::Path::new("repo")));
//! let areas = Areas::build(&graph, &tree);
//! if let Some(follow) = Curriculum::new(&graph, &tree, &areas).follow_request() {
//!     for (step, at) in follow.path.path.steps.iter().zip(&follow.steps) {
//!         let flag = at.via.as_ref().and_then(|h| h.confidence_label());
//!         println!("{} {}", step.title, flag.unwrap_or_default());
//!     }
//! }
//! # Ok::<(), cairn_core::Error>(())
//! ```
//!
//! **Entry.** The [entry points](crate::entry) are detected, and the path
//! starts at the strongest one that calls anything: an entry with at least
//! one hop comes first, then the stronger [kind](crate::entry::EntryKind),
//! then the one whose chain leads furthest, then the node id.
//!
//! **Hops.** A hop is a `calls` edge. An [`Confidence::Ambiguous`] edge is
//! never one. A hop on the chain must be trusted: `EXTRACTED`, or `INFERRED`
//! with a score of at least [`MIN_INFERRED_SCORE`], the threshold of #71.
//! That admits graphify's Rust calls (0.85) and the calls Cairn infers from
//! a receiver's type (0.8, #69), and refuses Cairn's guesses by name (0.5).
//! A call into test code or to a name outside the repository is not a hop.
//! A utility hub, called by at least [`HUB_MIN_CALLERS`] production
//! functions in at least [`HUB_MIN_FILES`] files, is never a hop on the
//! chain: it would lead the reader away from the request into shared code.
//!
//! **Chain.** Each node gets the value of the best chain from it, computed
//! once over the condensation of the trusted call graph (cycles are
//! strongly connected components, through [`Order`]): the most a chain can
//! gain, where a hop gains 1 when `EXTRACTED` and its score when `INFERRED`.
//! The walk follows the callee whose hop plus chain value is highest, so it
//! goes where the request goes furthest and, at equal length, over extracted
//! and better-scored edges; ties fall to the node id. It never visits a node
//! twice and stops at a leaf or after [`MAX_FOLLOW_STEPS`] steps.
//!
//! **Side steps.** Every other callee of a step, trusted or not, hub or not,
//! is offered as a [`SideStep`] with its hop, at most [`MAX_SIDE_STEPS`] per
//! step, strongest first.
//!
//! **Confidence.** A step reached over an `INFERRED` edge names the edge's
//! confidence in its title (`dispatch calls create_note (inferred, 0.85)`)
//! and in its line of `why`, and carries it as a [`Hop`].
//!
//! Ids: the path is [`FOLLOW_REQUEST_ID`]; a step is
//! `follow-request/<node id>` ([`follow_request_step_id`]), so progress on
//! a step survives the path being regenerated.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use cairn_core::{
    Confidence, Edge, NarrationSlot, Node, NodeId, Path, PathId, PathKind, Relation, SlotKind,
    Step, StepId,
};

use super::step::{lines, minutes_for_lines, source_of, step_id};
use super::{Curriculum, GeneratedPath};
use crate::entry::{Context, Detectors, EntryPoint, bare_name, is_test_node};
use crate::order::{MIN_INFERRED_SCORE, Order};

/// The id of the Follow a request path.
pub const FOLLOW_REQUEST_ID: &str = "follow-request";

/// The most steps the path has, the entry included.
pub const MAX_FOLLOW_STEPS: usize = 10;

/// The most side steps one step offers.
pub const MAX_SIDE_STEPS: usize = 5;

/// A callee with at least this many production callers...
pub const HUB_MIN_CALLERS: usize = 5;

/// ...in at least this many files is a utility hub, never a hop on the chain.
pub const HUB_MIN_FILES: usize = 3;

/// The step id of a node on the Follow a request path.
pub fn follow_request_step_id(node: &NodeId) -> String {
    step_id(FOLLOW_REQUEST_ID, node.as_str())
}

/// One call from a step to the next, or to a side step: the `calls` edge it
/// rests on.
#[derive(Debug, Clone, PartialEq)]
pub struct Hop {
    /// The caller.
    pub from: NodeId,
    /// The callee.
    pub to: NodeId,
    /// How the edge was come by. Never [`Confidence::Ambiguous`].
    pub confidence: Confidence,
    /// The edge's score, from 0 to 1. `None` when it has none.
    pub score: Option<f64>,
    /// Whether Cairn inferred the call (#69) rather than graphify.
    pub by_cairn: bool,
    /// The file of the call site, when known.
    pub file: Option<String>,
    /// The line of the call site, when known.
    pub line: Option<u32>,
    /// The edge's note: for a call Cairn inferred, how it was resolved.
    pub context: Option<String>,
}

impl Hop {
    fn new(edge: &Edge) -> Self {
        Self {
            from: edge.source.clone(),
            to: edge.target.clone(),
            confidence: edge.confidence,
            score: edge.score,
            by_cairn: cairn_enrich::calls::is_cairn_inferred(edge),
            file: edge.file.clone(),
            line: edge.line,
            context: edge.context.clone(),
        }
    }

    /// Whether the edge is `INFERRED`, so its confidence must be shown.
    pub fn is_inferred(&self) -> bool {
        self.confidence == Confidence::Inferred
    }

    /// Whether the hop may be on the chain: `EXTRACTED`, or `INFERRED` with
    /// a score of at least [`MIN_INFERRED_SCORE`] (or no score at all).
    pub fn is_trusted(&self) -> bool {
        match self.confidence {
            Confidence::Extracted => true,
            Confidence::Inferred => self.score.is_none_or(|s| s >= MIN_INFERRED_SCORE),
            Confidence::Ambiguous => false,
        }
    }

    /// `(inferred, 0.85)` for an `INFERRED` hop, `(inferred)` when it has no
    /// score; `None` for an `EXTRACTED` one.
    pub fn confidence_label(&self) -> Option<String> {
        self.is_inferred().then(|| match self.score {
            Some(s) => format!("(inferred, {s:.2})"),
            None => "(inferred)".to_owned(),
        })
    }

    /// What a hop on the chain gains: 1 when extracted, its score when
    /// inferred.
    fn gain(&self) -> f64 {
        match self.confidence {
            Confidence::Extracted => 1.0,
            _ => self.score.unwrap_or(MIN_INFERRED_SCORE).clamp(0.0, 1.0),
        }
    }
}

/// Why a callee is a side step and not the next step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideReason {
    /// The chain through it is shorter than the one the path follows.
    Shorter,
    /// It is a utility called from many places.
    Hub {
        /// How many production functions call it.
        callers: usize,
    },
    /// The call is `INFERRED` below [`MIN_INFERRED_SCORE`]: a guess.
    Guess,
}

/// A call the path does not follow, offered beside a step.
#[derive(Debug, Clone, PartialEq)]
pub struct SideStep {
    /// The callee.
    pub node: NodeId,
    /// The call.
    pub hop: Hop,
    /// Why the path does not follow it.
    pub reason: SideReason,
}

/// What the path knows about one of its steps beyond the [`Step`].
#[derive(Debug, Clone, PartialEq)]
pub struct RequestStep {
    /// The call that reaches the step. `None` for the entry.
    pub via: Option<Hop>,
    /// The other calls the step makes, strongest first.
    pub side: Vec<SideStep>,
}

/// The Follow a request path, with the entry it starts at and each step's
/// hop and side steps.
#[derive(Debug, Clone, PartialEq)]
pub struct FollowRequest {
    /// The path and its lines of `why`.
    pub path: GeneratedPath,
    /// Where the path starts.
    pub entry: EntryPoint,
    /// One per step, in the order of `path.path.steps`.
    pub steps: Vec<RequestStep>,
    /// Whether the chain goes on past the last step.
    pub truncated: bool,
}

impl<'a> Curriculum<'a> {
    /// The context entry-point detectors read: the graph and the enriched
    /// nodes, when there are any.
    pub fn entry_context(&self) -> Context<'a> {
        let cx = Context::new(self.graph);
        match self.lookup {
            Some(l) => cx.with_nodes(l),
            None => cx,
        }
    }

    /// The Follow a request path from the entry points the default
    /// [`Detectors`] find. `None` when no entry point calls anything.
    pub fn follow_request(&self) -> Option<FollowRequest> {
        self.follow_request_with(&Detectors::default())
    }

    /// The Follow a request path from the entry points `detectors` find.
    pub fn follow_request_with(&self, detectors: &Detectors) -> Option<FollowRequest> {
        let calls = Calls::build(self);
        let entry = detectors
            .detect(&self.entry_context())
            .into_iter()
            .map(|e| {
                let value = calls.value(&e.node);
                let moves = calls.next(&e.node, &BTreeSet::new()).is_some();
                (e, moves, value)
            })
            .min_by(|(a, am, av), (b, bm, bv)| {
                bm.cmp(am)
                    .then(a.kind.cmp(&b.kind))
                    .then(bv.total_cmp(av))
                    .then_with(|| a.node.cmp(&b.node))
            })
            .filter(|(_, moves, _)| *moves)?
            .0;
        Some(calls.follow(self, entry))
    }

    /// The Follow a request path from a given entry point, as when the
    /// reader picks another one. `None` when the node is not in the graph.
    pub fn follow_request_from(&self, entry: EntryPoint) -> Option<FollowRequest> {
        self.node(&entry.node)?;
        Some(Calls::build(self).follow(self, entry))
    }
}

/// The best edge from a caller to each callee, and what the walk needs.
struct Calls<'g> {
    /// Caller to callee to the strongest `calls` edge between them.
    out: HashMap<&'g NodeId, BTreeMap<&'g NodeId, Hop>>,
    /// Callee to how many production callers it has, and in how many files.
    callers: HashMap<&'g NodeId, (usize, usize)>,
    /// The value of the best chain from each node.
    value: HashMap<NodeId, f64>,
    /// A method's owner type, by name.
    owner: HashMap<&'g NodeId, &'g str>,
}

impl<'g> Calls<'g> {
    fn build(c: &Curriculum<'g>) -> Self {
        let graph = c.graph;
        let target_ok = |id: &NodeId| {
            c.node(id).is_some_and(|n| {
                n.file.is_some() && n.kind != cairn_core::NodeKind::External && !is_test_node(n)
            })
        };
        let mut out: HashMap<&'g NodeId, BTreeMap<&'g NodeId, Hop>> = HashMap::new();
        let mut owner: HashMap<&'g NodeId, &'g str> = HashMap::new();
        for e in graph.edges() {
            if e.relation.as_str() == Relation::METHOD {
                if let Some(o) = graph.node(&e.source) {
                    // Two owners (an `impl` and its type) read the same once
                    // generics are cut; keep the first by id.
                    let name = type_name(&o.label);
                    owner
                        .entry(&e.target)
                        .and_modify(|n| {
                            if name < *n {
                                *n = name
                            }
                        })
                        .or_insert(name);
                }
                continue;
            }
            if e.relation.as_str() != Relation::CALLS
                || e.confidence == Confidence::Ambiguous
                || e.source == e.target
                || graph.node(&e.source).is_none()
                || !target_ok(&e.target)
            {
                continue;
            }
            let hop = Hop::new(e);
            let slot = out.entry(&e.source).or_default();
            match slot.get(&e.target) {
                Some(have) if stronger(have, &hop) != Ordering::Less => {}
                _ => {
                    slot.insert(&e.target, hop);
                }
            }
        }

        // Production callers over trusted calls, for the hub test.
        let mut by: HashMap<&'g NodeId, (BTreeSet<&'g NodeId>, BTreeSet<&'g str>)> = HashMap::new();
        for (&from, callees) in &out {
            let Some(caller) = c.node(from) else { continue };
            if is_test_node(caller) {
                continue;
            }
            for (&to, hop) in callees {
                if hop.is_trusted() {
                    let entry = by.entry(to).or_default();
                    entry.0.insert(from);
                    if let Some(f) = caller.file.as_deref() {
                        entry.1.insert(f);
                    }
                }
            }
        }
        let callers = by
            .into_iter()
            .map(|(k, (n, f))| (k, (n.len(), f.len())))
            .collect();

        let mut calls = Self {
            out,
            callers,
            value: HashMap::new(),
            owner,
        };
        calls.value = calls.chain_values();
        calls
    }

    /// Whether `id` is a utility hub.
    fn is_hub(&self, id: &NodeId) -> bool {
        self.callers
            .get(id)
            .is_some_and(|&(n, f)| n >= HUB_MIN_CALLERS && f >= HUB_MIN_FILES)
    }

    /// Whether the walk may take `hop`.
    fn walkable(&self, hop: &Hop) -> bool {
        hop.is_trusted() && !self.is_hub(&hop.to)
    }

    /// The value of the best chain from each node, over the condensation of
    /// the walkable calls: callees come first in the order, so each value is
    /// known before its callers need it. A call inside a cycle adds nothing.
    fn chain_values(&self) -> HashMap<NodeId, f64> {
        let mut ids: BTreeSet<&NodeId> = BTreeSet::new();
        let mut deps = Vec::new();
        for (&from, callees) in &self.out {
            for (&to, hop) in callees {
                if self.walkable(hop) {
                    ids.insert(from);
                    ids.insert(to);
                    deps.push((from.clone(), to.clone()));
                }
            }
        }
        let order = Order::new(ids.into_iter().cloned(), deps);
        let mut value: HashMap<NodeId, f64> = HashMap::new();
        for e in order.entries() {
            let best = self
                .out
                .get(&e.id)
                .into_iter()
                .flatten()
                .filter(|(to, hop)| self.walkable(hop) && !order.same_component(&e.id, to))
                .map(|(to, hop)| hop.gain() + value.get(*to).copied().unwrap_or(0.0))
                .fold(0.0, f64::max);
            value.insert(e.id.clone(), best);
        }
        value
    }

    fn value(&self, id: &NodeId) -> f64 {
        self.value.get(id).copied().unwrap_or(0.0)
    }

    /// What a hop is worth to the walk: its gain plus the chain after it.
    fn worth(&self, hop: &Hop) -> f64 {
        hop.gain() + self.value(&hop.to)
    }

    /// The hop the walk takes from `from`, avoiding `seen`.
    fn next(&self, from: &NodeId, seen: &BTreeSet<NodeId>) -> Option<&Hop> {
        self.out
            .get(from)?
            .values()
            .filter(|h| self.walkable(h) && !seen.contains(&h.to))
            .max_by(|a, b| {
                self.worth(a)
                    .total_cmp(&self.worth(b))
                    .then_with(|| stronger(a, b))
                    .then_with(|| b.to.cmp(&a.to))
            })
    }

    /// The chain from `entry`, as a path.
    fn follow(&self, c: &Curriculum<'_>, entry: EntryPoint) -> FollowRequest {
        let mut chain: Vec<(NodeId, Option<Hop>)> = vec![(entry.node.clone(), None)];
        let mut seen: BTreeSet<NodeId> = BTreeSet::from([entry.node.clone()]);
        let mut truncated = false;
        loop {
            let at = &chain[chain.len() - 1].0;
            let Some(hop) = self.next(at, &seen) else {
                break;
            };
            if chain.len() == MAX_FOLLOW_STEPS {
                truncated = true;
                break;
            }
            seen.insert(hop.to.clone());
            chain.push((hop.to.clone(), Some(hop.clone())));
        }

        let mut steps = Vec::with_capacity(chain.len());
        let mut why = Vec::with_capacity(chain.len());
        let mut extra = Vec::with_capacity(chain.len());
        for (i, (id, via)) in chain.iter().enumerate() {
            let node = c.node(id);
            let name = node.map_or_else(|| id.to_string(), |n| self.display(n));
            let next = chain.get(i + 1).map(|(n, _)| n);
            let side = self.side_steps(id, next, &seen);

            let title = match via {
                None => format!("Execution starts in {name}"),
                Some(h) => {
                    let from = c
                        .node(&h.from)
                        .map_or_else(|| h.from.to_string(), |n| self.display(n));
                    match h.confidence_label() {
                        Some(l) => format!("{from} calls {name} {l}"),
                        None => format!("{from} calls {name}"),
                    }
                }
            };
            let source = node.and_then(source_of);
            let minutes = minutes_for_lines(source.as_ref().map_or(1, |s| lines(s.span)));
            let step_id = follow_request_step_id(id);
            steps.push(Step {
                id: StepId::new(step_id),
                title,
                focus: vec![id.clone()],
                source,
                slot: NarrationSlot {
                    kind: SlotKind::Node,
                    id: id.to_string(),
                },
                checkpoint: None,
                minutes,
            });

            let mut line = match via {
                None => entry.why.clone(),
                Some(h) => self.hop_line(c, h),
            };
            if !side.is_empty() {
                let names: Vec<String> = side
                    .iter()
                    .map(|s| {
                        c.node(&s.node)
                            .map_or_else(|| s.node.to_string(), |n| self.display(n))
                    })
                    .collect();
                line.push_str(&format!(
                    " Also calls {}, offered as side steps.",
                    super::step::list(&names)
                ));
            }
            if next.is_none() {
                line.push_str(if truncated {
                    " The chain goes on; the path stops here to stay short."
                } else if self.out.get(id).is_some_and(|m| !m.is_empty()) {
                    " The request ends here: what it calls further is a utility or a guess."
                } else {
                    " It calls nothing else in the repository, so the request ends here."
                });
            }
            why.push(line);
            extra.push(RequestStep {
                via: via.clone(),
                side,
            });
        }

        FollowRequest {
            path: GeneratedPath {
                path: Path {
                    id: PathId::new(FOLLOW_REQUEST_ID),
                    kind: PathKind::FollowRequest,
                    title: "Follow a request".to_owned(),
                    steps,
                },
                why,
            },
            entry,
            steps: extra,
            truncated,
        }
    }

    /// The calls of `from` the path does not follow, strongest first.
    fn side_steps(
        &self,
        from: &NodeId,
        next: Option<&NodeId>,
        on_chain: &BTreeSet<NodeId>,
    ) -> Vec<SideStep> {
        let mut side: Vec<SideStep> = self
            .out
            .get(from)
            .into_iter()
            .flatten()
            .filter(|(to, _)| Some(**to) != next && !on_chain.contains(**to))
            .map(|(to, hop)| SideStep {
                node: (*to).clone(),
                hop: hop.clone(),
                reason: if !hop.is_trusted() {
                    SideReason::Guess
                } else if self.is_hub(to) {
                    SideReason::Hub {
                        callers: self.callers.get(*to).map_or(0, |c| c.0),
                    }
                } else {
                    SideReason::Shorter
                },
            })
            .collect();
        side.sort_by(|a, b| {
            b.hop
                .is_trusted()
                .cmp(&a.hop.is_trusted())
                .then_with(|| self.worth(&b.hop).total_cmp(&self.worth(&a.hop)))
                .then_with(|| a.node.cmp(&b.node))
        });
        side.truncate(MAX_SIDE_STEPS);
        side
    }

    /// One line on the call that reaches a step.
    fn hop_line(&self, c: &Curriculum<'_>, hop: &Hop) -> String {
        let from = c
            .node(&hop.from)
            .map_or_else(|| hop.from.to_string(), |n| self.display(n));
        let at = match (&hop.file, hop.line) {
            (Some(f), Some(l)) => format!(" at {f}:{l}"),
            (Some(f), None) => format!(" in {f}"),
            _ => String::new(),
        };
        let score = hop.score.map(|s| format!(", confidence {s:.2}"));
        let how = match (hop.confidence, hop.by_cairn) {
            (Confidence::Extracted, _) => "graphify read the call from the source".to_owned(),
            (_, true) => {
                let way = match hop.context.as_deref() {
                    Some(cairn_enrich::calls::CONTEXT_TYPED) => " from the receiver's type",
                    Some(cairn_enrich::calls::CONTEXT_BY_NAME) => " by name only",
                    _ => "",
                };
                format!(
                    "INFERRED: Cairn resolved the call{way}{}",
                    score.unwrap_or_default()
                )
            }
            _ => format!(
                "INFERRED: graphify inferred the call{}",
                score.unwrap_or_default()
            ),
        };
        format!("Called by {from}{at}; {how}.")
    }

    /// A node's name in prose: `Type::method` (Rust) or `Type.method` for
    /// a method, else its bare name.
    fn display(&self, node: &Node) -> String {
        let name = bare_name(node);
        match self.owner.get(&node.id) {
            Some(owner) if !owner.is_empty() => {
                let sep = if node.file.as_deref().is_some_and(|f| f.ends_with(".rs")) {
                    "::"
                } else {
                    "."
                };
                format!("{owner}{sep}{name}")
            }
            _ => name.to_owned(),
        }
    }
}

/// A type's name without generics: `NoteService<S>` reads `NoteService`.
fn type_name(label: &str) -> &str {
    label.split('<').next().unwrap_or(label).trim()
}

/// Orders two hops by how much they can be trusted: confidence, then score.
fn stronger(a: &Hop, b: &Hop) -> Ordering {
    a.confidence
        .cmp(&b.confidence)
        .then_with(|| a.score.unwrap_or(0.0).total_cmp(&b.score.unwrap_or(0.0)))
}
