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
//! then, of two mains, the surer file by
//! [`main_rank`](crate::entry::main_rank) (a package's `src/main.rs` before
//! a `src/bin/` helper), then the one whose chain leads furthest, then the
//! node id. Fixtures,
//! examples and build scripts give no entry point unless the repository has
//! no other (see
//! [`is_beside_the_program`](crate::entry::is_beside_the_program)).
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
//! **Chain.** Each node gets the worth of the best chain from it, computed
//! once over the condensation of the trusted call graph (cycles are
//! strongly connected components, through [`Order`]): first how many hops
//! the chain has, then how sure they are, where a hop counts 1 when
//! `EXTRACTED` and its score when `INFERRED`. The walk follows the callee
//! whose hop and chain are worth most, so it goes where the request goes
//! furthest and, at equal length, over extracted and better-scored edges;
//! ties fall to the node id. Inside a cycle (recursion) the walk takes a
//! shortest way to the member that leaves the cycle best, then leaves; each
//! member is worth that way plus the way out. It never visits a
//! node twice and stops at a leaf or after [`MAX_FOLLOW_STEPS`] steps.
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
//!
//! **A system.** The walk runs over the merged graph, so it continues into
//! another repository over a `calls` edge it trusts (an edge between
//! repositories is `INFERRED`, so at a score of at least
//! [`MIN_INFERRED_SCORE`]) and offers a weaker one as a side step, a guess.
//! A step reached over such a hop says in its line that the call crosses
//! from one repository into the other. The path is named after the
//! repository of its entry point ([`super::in_repo_id`]); with
//! [`Curriculum::follow_request_in`] the entry point is one of that
//! repository's. The path rules (`main_rank`, the test check) read files as
//! paths inside their repository.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use cairn_core::{
    Confidence, Edge, NarrationSlot, Node, NodeId, Path, PathId, PathKind, Relation, SlotKind,
    Step, StepId,
};

use super::step::{lines, minutes_for_lines, source_of, step_id};
use super::{Curriculum, GeneratedPath};
use crate::entry::{Context, Detectors, EntryKind, EntryPoint, bare_name, is_test_node, main_rank};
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
    /// Whether the call joins two repositories of a system. Such a hop is
    /// `INFERRED` whatever the edge says, and needs a score.
    pub crosses: bool,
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
            crosses: false,
        }
    }

    /// Whether the edge is `INFERRED`, so its confidence must be shown.
    pub fn is_inferred(&self) -> bool {
        self.confidence == Confidence::Inferred
    }

    /// Whether the hop may be on the chain: `EXTRACTED`, or `INFERRED` with
    /// a score of at least [`MIN_INFERRED_SCORE`] (or no score at all). A
    /// hop between two repositories needs the score.
    pub fn is_trusted(&self) -> bool {
        if self.crosses {
            return crate::order::trusted_across(self.confidence, self.score);
        }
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
    /// The chain through it is as long or longer, but the path took
    /// another: over a stronger edge, first by id at a full tie, or as the
    /// way out of a cycle.
    AsLong,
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
        self.follow_request_with_in(detectors, None)
    }

    /// The Follow a request path of one repository of a system, by its
    /// hierarchy item: from the entry points the default [`Detectors`] find
    /// in it. `None` when none of them calls anything, or for an id that is
    /// no repository of a system.
    pub fn follow_request_in(&self, repo: &cairn_core::HierarchyId) -> Option<FollowRequest> {
        let item = self.tree.repos().into_iter().find(|r| r.id == *repo)?;
        self.follow_request_with_in(&Detectors::default(), Some(item))
    }

    pub(super) fn follow_request_with_in(
        &self,
        detectors: &Detectors,
        scope: super::Scope<'_>,
    ) -> Option<FollowRequest> {
        let calls = self.calls();
        let entry = detectors
            .detect_in(&self.entry_context(), scope.map(|r| r.label.as_str()))
            .into_iter()
            .map(|e| {
                let moves = calls.next(&e.node, &BTreeSet::new()).is_some();
                // Smallest first: moves, kind, furthest, id.
                // Of two mains, a package's `src/main.rs` before a `src/bin/` helper (#73).
                let rank = match e.kind {
                    EntryKind::Binary | EntryKind::Main => {
                        crate::entry::repo_file_of(self.graph, &e.node).map_or(u8::MAX, main_rank)
                    }
                    _ => 0,
                };
                let key = (
                    !moves,
                    e.kind,
                    rank,
                    std::cmp::Reverse(calls.value(&e.node)),
                    e.node.clone(),
                );
                (key, e)
            })
            .min_by(|(a, _), (b, _)| a.cmp(b))
            .filter(|((stuck, ..), _)| !stuck)?
            .1;
        Some(self.named(calls.follow(self, entry)))
    }

    /// The Follow a request path from a given entry point, as when the
    /// reader picks another one. `None` when the node is not in the graph.
    pub fn follow_request_from(&self, entry: EntryPoint) -> Option<FollowRequest> {
        self.node(&entry.node)?;
        Some(self.named(self.calls().follow(self, entry)))
    }

    /// The path named after the repository of its entry point, in a system.
    fn named(&self, mut f: FollowRequest) -> FollowRequest {
        if self.tree.is_system()
            && let Some(name) = self.graph.repo_of(&f.entry.node)
        {
            f.path = super::in_repo(f.path, name);
        }
        f
    }
}

/// The best edge from a caller to each callee, and what the walk needs.
pub(super) struct Calls<'g> {
    /// Caller to callee to the strongest `calls` edge between them.
    out: HashMap<&'g NodeId, BTreeMap<&'g NodeId, Hop>>,
    /// Callee to how many production callers it has, and in how many files.
    callers: HashMap<&'g NodeId, (usize, usize)>,
    /// The worth of the best chain from each node.
    value: HashMap<NodeId, Worth>,
    /// The components of the walkable call graph.
    order: Order<NodeId>,
    /// For each member of a cycle that can be left: the way out.
    cycle: HashMap<NodeId, Route>,
    /// A method's owner type, by name.
    owner: HashMap<&'g NodeId, &'g str>,
}

impl<'g> Calls<'g> {
    pub(super) fn build(c: &Curriculum<'g>) -> Self {
        let graph = c.graph;
        let target_ok = |id: &NodeId| {
            c.node(id).is_some_and(|n| {
                n.file.is_some()
                    && n.kind != cairn_core::NodeKind::External
                    && !is_test_node(graph, n)
            })
        };
        let mut out: HashMap<&'g NodeId, BTreeMap<&'g NodeId, Hop>> = HashMap::new();
        let mut owner: HashMap<&'g NodeId, &'g str> = HashMap::new();
        for e in graph.edges() {
            if e.relation.as_str() == Relation::METHOD {
                if let Some(o) = graph.node(&e.source) {
                    // A method with two owners (an `impl` block and its
                    // type) keeps the smaller name, whatever the edge order.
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
            let mut hop = Hop::new(e);
            // A call between repositories is never taken as `EXTRACTED`.
            hop.crosses = crate::order::crosses(graph, e);
            hop.confidence = crate::order::confidence_in(graph, e);
            let slot = out.entry(&e.source).or_default();
            match slot.get(&e.target) {
                Some(have) if same_pair_order(have, &hop) != Ordering::Less => {}
                _ => {
                    slot.insert(&e.target, hop);
                }
            }
        }

        // Production callers over trusted calls, for the hub test.
        let mut by: HashMap<&'g NodeId, (BTreeSet<&'g NodeId>, BTreeSet<&'g str>)> = HashMap::new();
        for (&from, callees) in &out {
            let Some(caller) = c.node(from) else { continue };
            if is_test_node(graph, caller) {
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
            order: Order::new(Vec::new(), Vec::new()),
            cycle: HashMap::new(),
            owner,
        };
        calls.chain_values();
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

    /// The walkable hops that leave `from`.
    fn walkable_from<'s>(&'s self, from: &NodeId) -> impl Iterator<Item = &'s Hop> {
        self.out
            .get(from)
            .into_iter()
            .flat_map(BTreeMap::values)
            .filter(|h| self.walkable(h))
    }

    /// The worth of the best chain from each node, over the condensation of
    /// the walkable calls: callees come first in the order, so each worth is
    /// known before its callers need it. Each member of a cycle gets a route:
    /// the next member on a shortest way, inside the cycle, to the member
    /// that leaves it best; it is worth that way plus the way out.
    fn chain_values(&mut self) {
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
        let mut value: HashMap<NodeId, Worth> = HashMap::new();
        let mut cycle: HashMap<NodeId, Route> = HashMap::new();
        let entries = order.entries();
        let mut i = 0;
        while i < entries.len() {
            let comp = entries[i].component;
            let len = entries[i..]
                .iter()
                .take_while(|e| e.component == comp)
                .count();
            let mut members: Vec<&NodeId> = entries[i..i + len].iter().map(|e| &e.id).collect();
            members.sort();
            i += len;
            // The best way out of the component from each member; the best
            // of those, first by id at a tie.
            let mut best: Option<(&NodeId, Worth)> = None;
            for &m in &members {
                let out = self
                    .walkable_from(m)
                    .filter(|h| !order.same_component(m, &h.to))
                    .map(|h| value.get(&h.to).copied().unwrap_or_default().then(h))
                    .max()
                    .unwrap_or_default();
                if best.is_none_or(|(_, b)| out > b) {
                    best = Some((m, out));
                }
            }
            let Some((star, worth)) = best else { continue };
            if members.len() < 2 || worth.hops == 0 {
                for &m in &members {
                    value.insert(m.clone(), worth);
                }
                continue;
            }
            // Breadth first from the way out, against the calls.
            let inside: BTreeSet<&NodeId> = members.iter().copied().collect();
            let mut callers: BTreeMap<&NodeId, Vec<&NodeId>> = BTreeMap::new();
            for &m in &members {
                for h in self.walkable_from(m) {
                    if let Some(&to) = inside.get(&h.to) {
                        callers.entry(to).or_default().push(m);
                    }
                }
            }
            // Each member is worth its route to the way out, then the way
            // out.
            let mut toward: HashMap<&NodeId, &NodeId> = HashMap::new();
            let mut route: HashMap<&NodeId, Worth> = HashMap::from([(star, worth)]);
            let mut queue = std::collections::VecDeque::from([star]);
            while let Some(y) = queue.pop_front() {
                let after = route[y];
                for &x in callers.get(y).into_iter().flatten() {
                    if !route.contains_key(x)
                        && let Some(hop) = self.out.get(x).and_then(|m| m.get(y))
                    {
                        route.insert(x, after.then(hop));
                        toward.insert(x, y);
                        queue.push_back(x);
                    }
                }
            }
            for &m in &members {
                value.insert(m.clone(), route.get(m).copied().unwrap_or(worth));
                cycle.insert(
                    m.clone(),
                    Route {
                        exit_at: star.clone(),
                        toward: toward.get(m).map(|&t| t.clone()),
                    },
                );
            }
        }
        self.value = value;
        self.order = order;
        self.cycle = cycle;
    }

    fn value(&self, id: &NodeId) -> Worth {
        self.value.get(id).copied().unwrap_or_default()
    }

    /// What a hop is worth to the walk: the hop, then the chain after it.
    fn worth(&self, hop: &Hop) -> Worth {
        self.value(&hop.to).then(hop)
    }

    /// The hop the walk takes from `from`, avoiding `seen`: the
    /// [best](Self::best) one. Inside a cycle that
    /// can be left, the walk takes the route to the way out, then leaves.
    fn next(&self, from: &NodeId, seen: &BTreeSet<NodeId>) -> Option<&Hop> {
        let fresh = |h: &&Hop| !seen.contains(&h.to);
        if let Some(route) = self.cycle.get(from) {
            if *from == route.exit_at {
                let out = self
                    .walkable_from(from)
                    .filter(fresh)
                    .filter(|h| !self.order.same_component(from, &h.to));
                if let Some(h) = self.best(out) {
                    return Some(h);
                }
            } else if let Some(t) = &route.toward
                && !seen.contains(t)
                && let Some(h) = self.out.get(from).and_then(|m| m.get(t))
            {
                return Some(h);
            }
        }
        self.best(self.walkable_from(from).filter(fresh))
    }

    /// The hop worth most, then the strongest, then the first by id.
    fn best<'s>(&self, hops: impl Iterator<Item = &'s Hop>) -> Option<&'s Hop> {
        hops.max_by(|a, b| {
            self.worth(a)
                .cmp(&self.worth(b))
                .then_with(|| stronger(a, b))
                .then_with(|| b.to.cmp(&a.to))
        })
    }

    /// The chain from `entry`, as a path.
    fn follow(&self, c: &Curriculum<'_>, entry: EntryPoint) -> FollowRequest {
        let mut chain: Vec<(NodeId, Option<Hop>)> = vec![(entry.node.clone(), None)];
        let mut seen: BTreeSet<NodeId> = BTreeSet::from([entry.node.clone()]);
        // The hop the walk would take after the last step, when the path is
        // cut short.
        let mut pending: Option<Hop> = None;
        loop {
            let at = &chain[chain.len() - 1].0;
            let Some(hop) = self.next(at, &seen) else {
                break;
            };
            if chain.len() == MAX_FOLLOW_STEPS {
                pending = Some(hop.clone());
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
            let taken = match chain.get(i + 1) {
                Some((_, via)) => via.as_ref(),
                None => pending.as_ref(),
            };
            let side = self.side_steps(id, taken, &seen);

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
                note: None,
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
                let what = if names.len() == 1 {
                    "a side step"
                } else {
                    "side steps"
                };
                line.push_str(&format!(
                    " It also calls {}, offered as {what}.",
                    super::step::list(&names)
                ));
            }
            if i + 1 == chain.len() {
                line.push_str(if pending.is_some() {
                    " The chain goes on; the path stops here to stay short."
                } else if self.out.get(id).is_some_and(|m| !m.is_empty()) {
                    " The request ends here: what else it calls is already on the path, a utility or a guess."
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
                    problems: Vec::new(),
                },
                why,
            },
            entry,
            steps: extra,
            truncated: pending.is_some(),
        }
    }

    /// The calls of `from` the path does not follow, strongest first.
    fn side_steps(
        &self,
        from: &NodeId,
        taken: Option<&Hop>,
        on_chain: &BTreeSet<NodeId>,
    ) -> Vec<SideStep> {
        let next = taken.map(|h| &h.to);
        let followed = taken.map(|h| self.worth(h)).unwrap_or_default();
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
                } else if self.worth(hop).hops < followed.hops {
                    SideReason::Shorter
                } else {
                    SideReason::AsLong
                },
            })
            .collect();
        side.sort_by(|a, b| {
            b.hop
                .is_trusted()
                .cmp(&a.hop.is_trusted())
                .then_with(|| self.worth(&b.hop).cmp(&self.worth(&a.hop)))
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
                    Some(cairn_enrich::calls::CONTEXT_PATH) => " from the module path",
                    _ => "",
                };
                format!(
                    "INFERRED: Cairn resolved the call{way}{}",
                    score.unwrap_or_default()
                )
            }
            // graphify linked it when it merged the graphs, or read it
            // from the source; between repositories it counts as inferred.
            _ if hop.crosses => format!(
                "INFERRED: graphify linked the call between the repositories{}",
                score.unwrap_or_default()
            ),
            _ => format!(
                "INFERRED: graphify inferred the call{}",
                score.unwrap_or_default()
            ),
        };
        // A call between two repositories of a system says so.
        let cross = match (c.graph.repo_of(&hop.from), c.graph.repo_of(&hop.to)) {
            (Some(a), Some(b)) if a != b => format!(" The call crosses from {a} into {b}."),
            _ => String::new(),
        };
        format!("Called by {from}{at}; {how}.{cross}")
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

/// What a chain is worth: how many hops it has, then how sure they are
/// (each hop adds [`Hop::gain`]). Length comes first, so the walk goes
/// where the request goes furthest; sureness breaks ties.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Worth {
    hops: u32,
    sure: f64,
}

impl Worth {
    /// This chain with `hop` in front of it.
    fn then(self, hop: &Hop) -> Self {
        Self {
            hops: self.hops.saturating_add(1),
            sure: self.sure + hop.gain(),
        }
    }
}

impl Eq for Worth {}

impl PartialOrd for Worth {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Worth {
    fn cmp(&self, other: &Self) -> Ordering {
        self.hops
            .cmp(&other.hops)
            .then_with(|| self.sure.total_cmp(&other.sure))
    }
}

/// How the walk leaves a cycle from one of its members.
#[derive(Debug, Clone)]
struct Route {
    /// The member with the best way out.
    exit_at: NodeId,
    /// The next member on a shortest way to `exit_at`. `None` at `exit_at`.
    toward: Option<NodeId>,
}

/// A type's name without generics: `NoteService<S>` reads `NoteService`.
fn type_name(label: &str) -> &str {
    label.split('<').next().unwrap_or(label).trim()
}

/// Of two edges between the same caller and callee, the one to keep is the
/// greater: the stronger, then the earlier call site, so the choice does not
/// depend on the order of the edges in `graph.json`.
fn same_pair_order(a: &Hop, b: &Hop) -> Ordering {
    stronger(a, b)
        .then_with(|| a.file.is_some().cmp(&b.file.is_some()))
        .then_with(|| a.line.is_some().cmp(&b.line.is_some()))
        .then_with(|| b.file.cmp(&a.file))
        .then_with(|| b.line.cmp(&a.line))
        // graphify's own edge over Cairn's, then by note.
        .then_with(|| b.by_cairn.cmp(&a.by_cairn))
        .then_with(|| b.context.cmp(&a.context))
}

/// Orders two hops by how much they can be trusted: confidence, then score.
fn stronger(a: &Hop, b: &Hop) -> Ordering {
    a.confidence
        .cmp(&b.confidence)
        .then_with(|| a.score.unwrap_or(0.0).total_cmp(&b.score.unwrap_or(0.0)))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use cairn_core::{Node, NodeId, PathKind};
    use cairn_graph::load::{Graph, parse_graph};
    use serde_json::{Value, json};

    use super::*;
    use crate::areas::Areas;
    use crate::entry::EntryKind;
    use crate::hierarchy::Hierarchy;
    use crate::order::testing::{TREES, graph, repo, shuffled};

    /// A fixture's graph with Cairn's additions (#69), as `Snapshot::build`
    /// makes it, and its enriched nodes.
    fn augmented(tree: &str, g: Graph) -> (Graph, HashMap<NodeId, Node>) {
        let mut g = g;
        g.resolve_crate_imports(&cairn_graph::load::SourceRoots::single(repo(tree)));
        let mut nodes: Vec<Node> = g.nodes().cloned().collect();
        cairn_enrich::enrich(
            &cairn_graph::load::SourceRoots::single(repo(tree)),
            &mut nodes,
        );
        g.add_inferred_edges(cairn_enrich::calls::infer(
            &cairn_graph::load::SourceRoots::single(repo(tree)),
            &nodes,
            g.edges(),
        ));
        (g, nodes.into_iter().map(|n| (n.id.clone(), n)).collect())
    }

    fn follow(g: &Graph, enriched: Option<&HashMap<NodeId, Node>>) -> Option<FollowRequest> {
        let tree = Hierarchy::build(g, None);
        let areas = Areas::build(g, &tree);
        let lookup = |id: &NodeId| enriched.and_then(|m| m.get(id));
        let c = Curriculum::new(g, &tree, &areas);
        match enriched {
            Some(_) => c.with_nodes(&lookup).follow_request(),
            None => c.follow_request(),
        }
    }

    fn render(f: &FollowRequest) -> String {
        let mut out = String::new();
        for (s, why) in f.path.path.steps.iter().zip(&f.path.why) {
            out.push_str(&format!("{} [{}]: {why}\n", s.title, s.focus[0]));
        }
        out
    }

    const DESIGNED: [&str; 7] = [
        "src_main_main",
        "src_app_handle_request",
        "src_router_dispatch",
        "src_handler_create_note",
        "src_service_noteservice_s_create",
        "src_store_memorystore_save",
        "src_validate_check_title",
    ];

    #[test]
    fn rust_notes_follows_the_designed_flow() {
        let (g, enriched) = augmented("rust-notes", graph("rust-notes"));
        let f = follow(&g, Some(&enriched)).expect("a path");
        println!("{}", render(&f));
        let ids: Vec<&str> = f
            .path
            .path
            .steps
            .iter()
            .map(|s| s.focus[0].as_str())
            .collect();
        assert_eq!(ids, DESIGNED);
        assert_eq!(f.entry.kind, EntryKind::Binary);
        assert_eq!(f.path.path.kind, PathKind::FollowRequest);
        assert_eq!(f.path.path.id.as_str(), FOLLOW_REQUEST_ID);
        assert!(!f.truncated);
        let titles: Vec<&str> = f.path.path.steps.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Execution starts in main",
                "main calls handle_request (inferred, 0.85)",
                "handle_request calls dispatch (inferred, 0.85)",
                "dispatch calls create_note (inferred, 0.85)",
                "create_note calls NoteService::create (inferred, 0.80)",
                "NoteService::create calls MemoryStore::save (inferred, 0.80)",
                "MemoryStore::save calls check_title (inferred, 0.85)",
            ]
        );
    }

    #[test]
    fn rust_notes_offers_the_other_calls_as_side_steps() {
        let (g, enriched) = augmented("rust-notes", graph("rust-notes"));
        let f = follow(&g, Some(&enriched)).unwrap();
        let side =
            |k: usize| -> Vec<&str> { f.steps[k].side.iter().map(|s| s.node.as_str()).collect() };
        assert_eq!(side(0), ["src_model_request_build"]);
        assert_eq!(
            side(1),
            [
                "src_service_noteservice_s_with_store",
                "src_store_memorystore_empty"
            ]
        );
        assert_eq!(side(2), ["src_handler_show_note"]);
        assert!(
            f.steps[2]
                .side
                .iter()
                .all(|s| s.reason == SideReason::Shorter)
        );
        assert!(f.path.why[2].contains("show_note, offered as a side step."));
        assert!(f.path.why[6].ends_with("so the request ends here."));
        let ids: Vec<&str> = f.path.path.steps.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids[0], "follow-request/src_main_main");
        assert_eq!(ids[6], "follow-request/src_validate_check_title");
    }

    #[test]
    fn without_cairn_calls_the_chain_stops_at_the_handler() {
        // graphify alone has no edge for `svc.create(..)`: #69 is what lets
        // the path reach the store and the leaf.
        let g = graph("rust-notes");
        let f = follow(&g, None).unwrap();
        let ids: Vec<&str> = f
            .path
            .path
            .steps
            .iter()
            .map(|s| s.focus[0].as_str())
            .collect();
        assert_eq!(ids, DESIGNED[..4]);
    }

    /// Checks what must hold on any path: hops are trusted `calls` edges of
    /// the graph, never ambiguous, and an inferred hop shows its confidence.
    fn assert_sound(g: &Graph, f: &FollowRequest) {
        let p = &f.path.path;
        assert_eq!(p.steps.len(), f.steps.len());
        assert_eq!(p.steps.len(), f.path.why.len());
        assert!(p.steps.len() >= 2 && p.steps.len() <= MAX_FOLLOW_STEPS);
        assert!(f.steps[0].via.is_none());
        assert_eq!(p.steps[0].focus[0], f.entry.node);
        let mut seen = BTreeSet::new();
        for (k, (s, at)) in p.steps.iter().zip(&f.steps).enumerate() {
            assert!(seen.insert(s.focus[0].clone()), "{} twice", s.focus[0]);
            assert_eq!(s.id.as_str(), follow_request_step_id(&s.focus[0]));
            assert!(!f.path.why[k].contains('\n'));
            for side in &at.side {
                assert_ne!(side.hop.confidence, Confidence::Ambiguous);
            }
            let Some(hop) = &at.via else { continue };
            assert_eq!(hop.from, p.steps[k - 1].focus[0]);
            assert_eq!(hop.to, s.focus[0]);
            assert!(hop.is_trusted());
            assert_ne!(hop.confidence, Confidence::Ambiguous);
            assert!(g.edges().any(|e| e.source == hop.from
                && e.target == hop.to
                && e.relation.as_str() == Relation::CALLS
                && e.confidence == hop.confidence
                && e.score == hop.score));
            if hop.is_inferred() {
                let label = hop.confidence_label().unwrap();
                assert!(s.title.ends_with(&label), "{}", s.title);
                assert!(f.path.why[k].contains("INFERRED"), "{}", f.path.why[k]);
                if let Some(score) = hop.score {
                    assert!(f.path.why[k].contains(&format!("confidence {score:.2}")));
                }
            } else {
                assert!(!s.title.contains("inferred"), "{}", s.title);
            }
        }
    }

    #[test]
    fn every_fixture_has_a_sound_request_path() {
        for tree in TREES {
            let (g, enriched) = augmented(tree, graph(tree));
            for f in [follow(&graph(tree), None), follow(&g, Some(&enriched))] {
                let f = f.unwrap_or_else(|| panic!("{tree}: no path"));
                println!("{tree}:\n{}", render(&f));
                assert_sound(&g, &f);
            }
        }
    }

    #[test]
    fn fixture_entries_are_the_designed_ones() {
        let first = |tree: &str| {
            let (g, enriched) = augmented(tree, graph(tree));
            let f = follow(&g, Some(&enriched)).unwrap();
            (f.entry.node.to_string(), f.entry.kind)
        };
        assert_eq!(
            first("rust-notes"),
            ("src_main_main".to_owned(), EntryKind::Binary)
        );
        // `python -m inventory` runs `cli.main` through `__main__.py`.
        assert_eq!(
            first("py-inventory"),
            ("inventory_cli_main".to_owned(), EntryKind::Binary)
        );
        assert_eq!(
            first("ts-shapes"),
            ("src_index_report".to_owned(), EntryKind::LibraryApi)
        );
    }

    #[test]
    fn the_path_is_the_same_whatever_the_input_order() {
        for tree in TREES {
            let (g, enriched) = augmented(tree, graph(tree));
            let want = follow(&g, Some(&enriched));
            for seed in 1..=6 {
                let (g, enriched) = augmented(tree, shuffled(tree, seed));
                assert_eq!(want, follow(&g, Some(&enriched)), "{tree} seed {seed}");
            }
        }
    }

    /// A small graph: `(id, file)` nodes, each a function, and
    /// `(source, target, confidence, score)` calls.
    fn synthetic(nodes: &[(&str, &str)], calls: &[(&str, &str, &str, f64)]) -> Graph {
        let named: Vec<(&str, &str, &str)> = nodes.iter().map(|(id, f)| (*id, *id, *f)).collect();
        synthetic_named(&named, calls)
    }

    /// As [`synthetic`], with each node's name given apart from its id.
    fn synthetic_named(nodes: &[(&str, &str, &str)], calls: &[(&str, &str, &str, f64)]) -> Graph {
        let nodes: Vec<Value> = nodes
            .iter()
            .enumerate()
            .map(|(i, (id, name, file))| {
                json!({
                    "id": id, "label": format!("{name}()"), "file_type": "code",
                    "source_file": file, "source_location": format!("L{}", i + 1),
                })
            })
            .collect();
        let links: Vec<Value> = calls
            .iter()
            .map(|(s, t, c, score)| {
                json!({
                    "source": s, "target": t, "relation": "calls",
                    "confidence": c, "confidence_score": score, "weight": 1.0,
                })
            })
            .collect();
        let doc = json!({
            "directed": true, "multigraph": false,
            "graph": {"schema_version": 1, "graphify_version": "0.9.128"},
            "nodes": nodes, "links": links,
        });
        parse_graph(doc.to_string().as_bytes()).unwrap()
    }

    fn chain(f: &FollowRequest) -> Vec<&str> {
        f.path
            .path
            .steps
            .iter()
            .map(|s| s.focus[0].as_str())
            .collect()
    }

    /// In a workspace, the binary crate's `src/main.rs` starts the request
    /// even when a `src/bin/` helper's chain leads further and its id sorts
    /// first (#73).
    #[test]
    fn a_workspace_follows_the_binary_crates_main() {
        let g = synthetic_named(
            &[
                ("a_fake_main", "main", "crates/agent/src/bin/fake-agent.rs"),
                ("a1", "a1", "crates/agent/src/a1.rs"),
                ("a2", "a2", "crates/agent/src/a2.rs"),
                ("a3", "a3", "crates/agent/src/a3.rs"),
                ("b_cli_main", "main", "crates/cli/src/main.rs"),
                ("b1", "b1", "crates/cli/src/b1.rs"),
            ],
            &[
                ("a_fake_main", "a1", "EXTRACTED", 1.0),
                ("a1", "a2", "EXTRACTED", 1.0),
                ("a2", "a3", "EXTRACTED", 1.0),
                ("b_cli_main", "b1", "EXTRACTED", 1.0),
            ],
        );
        let f = follow(&g, None).expect("a path");
        assert_eq!(chain(&f), ["b_cli_main", "b1"]);
    }

    #[test]
    fn an_ambiguous_edge_is_never_a_step() {
        // The ambiguous edge leads further, and is still not taken.
        let g = synthetic(
            &[
                ("main", "src/main.rs"),
                ("a", "src/a.rs"),
                ("b", "src/b.rs"),
                ("c", "src/c.rs"),
                ("d", "src/d.rs"),
            ],
            &[
                ("main", "a", "AMBIGUOUS", 0.2),
                ("a", "b", "EXTRACTED", 1.0),
                ("b", "c", "EXTRACTED", 1.0),
                ("main", "d", "EXTRACTED", 1.0),
            ],
        );
        let f = follow(&g, None).unwrap();
        assert_eq!(chain(&f), ["main", "d"]);
        assert!(f.steps.iter().all(|s| s.side.is_empty()));
    }

    #[test]
    fn a_guess_is_a_flagged_side_step_not_a_hop() {
        let g = synthetic(
            &[
                ("main", "src/main.rs"),
                ("a", "src/a.rs"),
                ("b", "src/b.rs"),
                ("c", "src/c.rs"),
            ],
            &[
                ("main", "a", "INFERRED", 0.5),
                ("a", "b", "EXTRACTED", 1.0),
                ("main", "c", "INFERRED", 0.85),
            ],
        );
        let f = follow(&g, None).unwrap();
        assert_eq!(chain(&f), ["main", "c"]);
        assert_eq!(f.path.path.steps[1].title, "main calls c (inferred, 0.85)");
        let side = &f.steps[0].side;
        assert_eq!(side.len(), 1);
        assert_eq!(side[0].node.as_str(), "a");
        assert_eq!(side[0].reason, SideReason::Guess);
        assert_eq!(side[0].hop.confidence_label().unwrap(), "(inferred, 0.50)");
        // With nothing but a guess to follow, there is no path at all.
        let g = synthetic(
            &[("main", "src/main.rs"), ("a", "src/a.rs")],
            &[("main", "a", "INFERRED", 0.5)],
        );
        assert!(follow(&g, None).is_none());
    }

    #[test]
    fn the_walk_goes_furthest_and_prefers_extracted_edges() {
        let g = synthetic(
            &[
                ("main", "src/main.rs"),
                ("short", "src/s.rs"),
                ("long", "src/l.rs"),
                ("deep", "src/d.rs"),
                ("x", "src/x.rs"),
                ("y", "src/y.rs"),
            ],
            &[
                ("main", "short", "EXTRACTED", 1.0),
                ("main", "long", "INFERRED", 0.85),
                ("long", "deep", "INFERRED", 0.85),
                // Two equally long ways on: the extracted one wins over a
                // lower id reached by inference.
                ("deep", "x", "INFERRED", 0.85),
                ("deep", "y", "EXTRACTED", 1.0),
            ],
        );
        let f = follow(&g, None).unwrap();
        assert_eq!(chain(&f), ["main", "long", "deep", "y"]);
        assert_eq!(f.steps[0].side[0].node.as_str(), "short");
        assert_eq!(f.steps[0].side[0].reason, SideReason::Shorter);
        assert_eq!(f.steps[2].side[0].node.as_str(), "x");
        assert_eq!(f.steps[2].side[0].reason, SideReason::AsLong);
        assert_eq!(f.path.path.steps[3].title, "deep calls y");
    }

    #[test]
    fn a_utility_hub_is_a_side_step() {
        // `log` is called from five functions in five files: a hub, even
        // though it leads to the deepest chain.
        let mut nodes = vec![
            ("main", "src/main.rs"),
            ("work", "src/work.rs"),
            ("done", "src/done.rs"),
            ("log", "src/log.rs"),
            ("fmt", "src/fmt.rs"),
            ("io", "src/io.rs"),
        ];
        let users = [
            ("u1", "src/u1.rs"),
            ("u2", "src/u2.rs"),
            ("u3", "src/u3.rs"),
            ("u4", "src/u4.rs"),
        ];
        nodes.extend(users);
        let mut calls = vec![
            ("main", "work", "EXTRACTED", 1.0),
            ("main", "log", "EXTRACTED", 1.0),
            ("work", "done", "EXTRACTED", 1.0),
            ("log", "fmt", "EXTRACTED", 1.0),
            ("fmt", "io", "EXTRACTED", 1.0),
        ];
        calls.extend(users.iter().map(|(u, _)| (*u, "log", "EXTRACTED", 1.0)));
        let g = synthetic(&nodes, &calls);
        let f = follow(&g, None).unwrap();
        assert_eq!(chain(&f), ["main", "work", "done"]);
        let side = &f.steps[0].side;
        assert_eq!(side[0].node.as_str(), "log");
        assert_eq!(side[0].reason, SideReason::Hub { callers: 5 });
    }

    #[test]
    fn a_long_chain_is_cut_and_a_cycle_is_walked_once() {
        let names: Vec<String> = (0..MAX_FOLLOW_STEPS + 3)
            .map(|i| format!("f{i:02}"))
            .collect();
        let files: Vec<String> = names.iter().map(|n| format!("src/{n}.rs")).collect();
        let mut nodes: Vec<(&str, &str)> = vec![("main", "src/main.rs")];
        nodes.extend(
            names
                .iter()
                .map(String::as_str)
                .zip(files.iter().map(String::as_str)),
        );
        let mut calls = vec![("main", names[0].as_str(), "EXTRACTED", 1.0)];
        for w in names.windows(2) {
            calls.push((w[0].as_str(), w[1].as_str(), "EXTRACTED", 1.0));
        }
        // A call back to the start closes a cycle.
        calls.push((
            names[names.len() - 1].as_str(),
            names[0].as_str(),
            "EXTRACTED",
            1.0,
        ));
        let g = synthetic(&nodes, &calls);
        let f = follow(&g, None).unwrap();
        assert_eq!(f.path.path.steps.len(), MAX_FOLLOW_STEPS);
        assert!(f.truncated);
        assert!(f.path.why.last().unwrap().contains("The chain goes on"));
        // Where the chain goes on is not offered as a side step.
        assert!(f.steps.last().unwrap().side.is_empty());
        assert_sound(&g, &f);
    }

    #[test]
    fn a_binary_beats_a_test_and_a_custom_detector_plugs_in() {
        let g = synthetic(
            &[
                ("main", "src/main.rs"),
                ("a", "src/a.rs"),
                ("test_it", "tests/it.rs"),
                ("b", "src/b.rs"),
                ("c", "src/c.rs"),
                ("route", "src/routes.rs"),
            ],
            &[
                ("main", "a", "EXTRACTED", 1.0),
                ("test_it", "b", "EXTRACTED", 1.0),
                ("b", "c", "EXTRACTED", 1.0),
                ("route", "c", "EXTRACTED", 1.0),
            ],
        );
        let f = follow(&g, None).unwrap();
        assert_eq!(f.entry.kind, EntryKind::Binary);
        assert_eq!(chain(&f), ["main", "a"]);

        struct Routes;
        impl crate::entry::Detector for Routes {
            fn name(&self) -> &'static str {
                "routes"
            }
            fn detect(&self, _: &Context<'_>) -> Vec<EntryPoint> {
                vec![EntryPoint {
                    node: NodeId::new("route"),
                    kind: EntryKind::Main,
                    why: "`route` answers GET /.".to_owned(),
                }]
            }
        }
        let tree = Hierarchy::build(&g, None);
        let areas = Areas::build(&g, &tree);
        let c = Curriculum::new(&g, &tree, &areas);
        let f = c
            .follow_request_with(&Detectors::empty().with(Routes))
            .unwrap();
        assert_eq!(chain(&f), ["route", "c"]);
        assert_eq!(f.path.why[0], "`route` answers GET /.");
        // A reader can start from any node.
        let f = c
            .follow_request_from(EntryPoint {
                node: NodeId::new("test_it"),
                kind: EntryKind::Test,
                why: "A test.".to_owned(),
            })
            .unwrap();
        assert_eq!(chain(&f), ["test_it", "b", "c"]);
        assert!(
            c.follow_request_from(EntryPoint {
                node: NodeId::new("nowhere"),
                kind: EntryKind::Test,
                why: String::new(),
            })
            .is_none()
        );
    }

    #[test]
    fn recursion_does_not_hide_the_long_chain() {
        // `p` and `q` call each other; only `q` leads on, far. A leaf `b`
        // with a lower id must not win.
        let g = synthetic(
            &[
                ("main", "src/main.rs"),
                ("b", "src/b.rs"),
                ("p", "src/p.rs"),
                ("q", "src/q.rs"),
                ("c", "src/c.rs"),
                ("d", "src/d.rs"),
                ("e", "src/e.rs"),
            ],
            &[
                ("main", "p", "EXTRACTED", 1.0),
                ("main", "b", "EXTRACTED", 1.0),
                ("p", "q", "EXTRACTED", 1.0),
                ("q", "p", "EXTRACTED", 1.0),
                ("q", "c", "EXTRACTED", 1.0),
                ("c", "d", "EXTRACTED", 1.0),
                ("d", "e", "EXTRACTED", 1.0),
            ],
        );
        let f = follow(&g, None).unwrap();
        assert_eq!(chain(&f), ["main", "p", "q", "c", "d", "e"]);
        // A larger cycle is crossed by its shortest way to the exit.
        let g = synthetic(
            &[
                ("main", "src/main.rs"),
                ("a", "src/a.rs"),
                ("b", "src/b.rs"),
                ("c", "src/c.rs"),
                ("out", "src/out.rs"),
                ("leaf", "src/leaf.rs"),
            ],
            &[
                ("main", "a", "EXTRACTED", 1.0),
                ("a", "b", "EXTRACTED", 1.0),
                ("b", "c", "EXTRACTED", 1.0),
                ("c", "a", "EXTRACTED", 1.0),
                ("a", "c", "EXTRACTED", 1.0),
                ("c", "out", "EXTRACTED", 1.0),
                ("out", "leaf", "EXTRACTED", 1.0),
            ],
        );
        let f = follow(&g, None).unwrap();
        assert_eq!(chain(&f), ["main", "a", "c", "out", "leaf"]);
        assert_sound(&g, &f);
        // The hops inside a cycle count: four members and an exit beat a
        // plain chain of three.
        let g = synthetic(
            &[
                ("main", "src/main.rs"),
                ("a", "src/a.rs"),
                ("b", "src/b.rs"),
                ("l", "src/l.rs"),
                ("p", "src/p.rs"),
                ("q", "src/q.rs"),
                ("r", "src/r.rs"),
                ("s", "src/s.rs"),
                ("x", "src/x.rs"),
            ],
            &[
                ("main", "a", "EXTRACTED", 1.0),
                ("a", "b", "EXTRACTED", 1.0),
                ("b", "l", "EXTRACTED", 1.0),
                ("main", "p", "EXTRACTED", 1.0),
                ("p", "q", "EXTRACTED", 1.0),
                ("q", "r", "EXTRACTED", 1.0),
                ("r", "s", "EXTRACTED", 1.0),
                ("s", "p", "EXTRACTED", 1.0),
                ("s", "x", "EXTRACTED", 1.0),
            ],
        );
        let f = follow(&g, None).unwrap();
        assert_eq!(chain(&f), ["main", "p", "q", "r", "s", "x"]);
        assert_eq!(f.steps[0].side[0].node.as_str(), "a");
        assert_eq!(f.steps[0].side[0].reason, SideReason::Shorter);
        assert_sound(&g, &f);
    }

    /// On a workspace that holds a sample program under `fixtures/` (and an
    /// example and a build script), the request starts at the real binary's
    /// `main` even when the sample's chain is longer, and says where it
    /// stops (#114).
    #[test]
    fn a_fixture_main_is_never_where_the_request_starts() {
        let g = synthetic_named(
            &[
                ("app_main", "main", "crates/app/src/main.rs"),
                ("app_run", "run", "crates/app/src/main.rs"),
                ("fx_main", "main", "fixtures/repos/notes/src/main.rs"),
                ("fx_a", "a", "fixtures/repos/notes/src/a.rs"),
                ("fx_b", "b", "fixtures/repos/notes/src/b.rs"),
                ("fx_c", "c", "fixtures/repos/notes/src/c.rs"),
                ("ex_main", "main", "crates/app/examples/demo/src/main.rs"),
                ("ex_a", "x", "crates/app/examples/demo/src/x.rs"),
                ("ex_b", "y", "crates/app/examples/demo/src/y.rs"),
                ("build_main", "main", "crates/app/build.rs"),
                ("build_a", "gen", "crates/app/build.rs"),
            ],
            &[
                ("app_main", "app_run", "EXTRACTED", 1.0),
                ("fx_main", "fx_a", "EXTRACTED", 1.0),
                ("fx_a", "fx_b", "EXTRACTED", 1.0),
                ("fx_b", "fx_c", "EXTRACTED", 1.0),
                ("ex_main", "ex_a", "EXTRACTED", 1.0),
                ("ex_a", "ex_b", "EXTRACTED", 1.0),
                ("build_main", "build_a", "EXTRACTED", 1.0),
            ],
        );
        let f = follow(&g, None).unwrap();
        assert_eq!(chain(&f), ["app_main", "app_run"]);
        assert!(
            f.path
                .why
                .last()
                .unwrap()
                .ends_with("so the request ends here."),
            "{:?}",
            f.path.why
        );
        // A repository that is only a sample still gets its request.
        let g = synthetic_named(
            &[
                ("fx_main", "main", "fixtures/repos/notes/src/main.rs"),
                ("fx_a", "a", "fixtures/repos/notes/src/a.rs"),
            ],
            &[("fx_main", "fx_a", "EXTRACTED", 1.0)],
        );
        assert_eq!(chain(&follow(&g, None).unwrap()), ["fx_main", "fx_a"]);
    }

    #[test]
    fn no_entry_point_means_no_path() {
        let g = synthetic(
            &[("a", "src/a.rs"), ("b", "src/b.rs")],
            &[("a", "b", "EXTRACTED", 1.0)],
        );
        assert!(follow(&g, None).is_none());
    }
}
