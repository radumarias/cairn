//! A domain view built in parts: which part of the code each request is about,
//! the requests, several at a time, and what brings their answers together.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use cairn_agent::{AgentError, Provider, Request};
use cairn_core::atlas::Atlas;
use cairn_core::{Domain, DomainFlow, DomainId, FlowId, Node, NodeId};
use cairn_graph::load::Graph;
use futures_util::StreamExt as _;
use futures_util::stream::FuturesUnordered;
use serde_json::Value;

use super::*;
use crate::modules;
use crate::narration::cite::clean_text;
use crate::progress::{Watch, count, some_of};

/// One part of a repository, such as a module: a name and its nodes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// What the agent is told the part is called.
    pub name: String,
    /// The nodes in it.
    pub nodes: HashSet<NodeId>,
}

/// What a build in parts needs besides the whole input: the graph, its
/// enriched nodes and how it divides into parts.
pub struct Parts<'a> {
    pub(super) graph: &'a Graph,
    nodes: &'a dyn EnrichedNodes,
    pub(super) parts: Vec<Part>,
    inputs: std::cell::OnceCell<Vec<DomainInput>>,
}

impl std::fmt::Debug for Parts<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Parts")
            .field("parts", &self.parts)
            .finish_non_exhaustive()
    }
}

impl<'a> Parts<'a> {
    /// `parts` of `graph`, whose enriched nodes `nodes` has.
    pub fn new(graph: &'a Graph, nodes: &'a dyn EnrichedNodes, parts: Vec<Part>) -> Self {
        Parts {
            graph,
            nodes,
            parts,
            inputs: std::cell::OnceCell::new(),
        }
    }

    /// The inputs to ask about one by one for `whole`. Each lists all its nodes,
    /// and every node of a part that can be listed is in one of them: a large
    /// part is cut into several, and small ones are put together, those that
    /// have the most to do with each other first. Only `whole` itself when it
    /// fits one prompt. Worked out once.
    pub fn inputs(&self, whole: &DomainInput) -> &[DomainInput] {
        self.inputs.get_or_init(|| {
            if whole.candidates <= MAX_PROMPT_NODES {
                return vec![whole.clone()];
            }
            let parts = self.parts.iter();
            let pieces: Vec<Part> = parts.flat_map(|p| self.pieces(whole, p)).collect();
            let groups = self.together(&pieces);
            groups
                .iter()
                .map(|group| {
                    let modules = group.iter().map(|&p| &pieces[p]);
                    let modules: Vec<_> = modules.map(|p| (p.name.as_str(), &p.nodes)).collect();
                    DomainInput::of_modules(whole, self.graph, self.nodes, &modules)
                })
                .collect()
        })
    }

    /// The nodes of `part` that a prompt may list, in pieces that each fit one,
    /// in the order of the files. A file is cut only when it is too large alone.
    fn pieces(&self, whole: &DomainInput, part: &Part) -> Vec<Part> {
        let ids = part.nodes.iter().filter(|id| whole.citeable(id));
        let nodes =
            ids.filter_map(|id| self.nodes.node(id).or_else(|| self.graph.node(id).cloned()));
        let mut nodes: Vec<Node> = nodes.filter(is_product_code).collect();
        nodes.sort_by(in_file_order);
        let mut pieces: Vec<HashSet<NodeId>> = Vec::new();
        for file in nodes.chunk_by(|a, b| a.file == b.file) {
            for some in file.chunks(MAX_PROMPT_NODES) {
                let ids = some.iter().map(|n| n.id.clone());
                match pieces.last_mut() {
                    Some(p) if p.len() + some.len() <= MAX_PROMPT_NODES => p.extend(ids),
                    _ => pieces.push(ids.collect()),
                }
            }
        }
        let of = pieces.len();
        let named = pieces.into_iter().enumerate().map(|(i, nodes)| Part {
            name: if of > 1 {
                format!("{} ({} of {of})", part.name, i + 1)
            } else {
                part.name.clone()
            },
            nodes,
        });
        named.collect()
    }

    /// The positions of `pieces` in groups that each fit one prompt. A piece
    /// joins the group with room that it has the most links with, the large ones
    /// first; then groups that are not full are put together.
    fn together(&self, pieces: &[Part]) -> Vec<Vec<usize>> {
        let mut of_node: HashMap<&NodeId, usize> = HashMap::new();
        for (p, piece) in pieces.iter().enumerate() {
            of_node.extend(piece.nodes.iter().map(|id| (id, p)));
        }
        let mut links: Vec<BTreeMap<usize, usize>> = vec![BTreeMap::new(); pieces.len()];
        for e in self.graph.edges().filter(|e| !e.relation.is_containment()) {
            if let (Some(&a), Some(&b)) = (of_node.get(&e.source), of_node.get(&e.target))
                && a != b
            {
                *links[a].entry(b).or_insert(0) += 1;
                *links[b].entry(a).or_insert(0) += 1;
            }
        }
        let mut order: Vec<usize> = (0..pieces.len()).collect();
        order.sort_by_key(|&p| (std::cmp::Reverse(pieces[p].nodes.len()), p));
        let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
        let mut group_of: Vec<Option<usize>> = vec![None; pieces.len()];
        for p in order {
            let size = pieces[p].nodes.len();
            let mut linked: BTreeMap<usize, usize> = BTreeMap::new();
            for (&other, n) in &links[p] {
                if let Some(g) = group_of[other] {
                    *linked.entry(g).or_insert(0) += n;
                }
            }
            let fits = |g: usize| groups[g].0 + size <= MAX_PROMPT_NODES;
            let best = linked.into_iter().filter(|(g, _)| fits(*g));
            let best = best.max_by_key(|&(g, n)| (n, std::cmp::Reverse(g)));
            let g = best.map_or(groups.len(), |(g, _)| g);
            if g == groups.len() {
                groups.push((0, Vec::new()));
            }
            groups[g].0 += size;
            groups[g].1.push(p);
            group_of[p] = Some(g);
        }
        groups.sort_by_key(|(size, of)| (std::cmp::Reverse(*size), of[0]));
        let mut full: Vec<(usize, Vec<usize>)> = Vec::new();
        for (size, of) in groups {
            match full.iter_mut().find(|f| f.0 + size <= MAX_PROMPT_NODES) {
                Some(f) => {
                    f.0 += size;
                    f.1.extend(of);
                }
                None => full.push((size, of)),
            }
        }
        for (_, of) in &mut full {
            of.sort_unstable();
        }
        full.into_iter().map(|(_, of)| of).collect()
    }

    /// `input` in two halves, or `None` when there is nothing to halve.
    fn halves(&self, whole: &DomainInput, input: &DomainInput) -> Option<[DomainInput; 2]> {
        let (a, b) = input.listed.split_at(input.listed.len() / 2);
        if a.is_empty() {
            return None;
        }
        let name = input.part.as_deref().unwrap_or("the product");
        let half = |ids: &[NodeId]| {
            let ids = ids.iter().cloned().collect();
            let half = DomainInput::of_modules(whole, self.graph, self.nodes, &[(name, &ids)]);
            DomainInput {
                // The files are in order, so each half has about half of them.
                modules: input.modules.min(input.modules / 2 + 1),
                ..half
            }
        };
        Some([half(a), half(b)])
    }
}

/// How `graph` divides into the parts of a build in parts: the modules of
/// `atlas`, which is its atlas, and as the last all the code beside the product,
/// such as its examples. A module with more than a prompt can list is divided by
/// `areas`.
pub fn module_parts(
    atlas: &Atlas,
    graph: &Graph,
    nodes: &dyn EnrichedNodes,
    areas: &[Part],
) -> Vec<Part> {
    let modules = crate::modules::of(atlas);
    let paths = atlas.files.iter().map(|f| f.path.as_str());
    let of_files = crate::modules::of_files(&modules, atlas.files.len());
    let module: HashMap<&str, Option<usize>> = paths.zip(of_files).collect();
    let name = |path: &str| match path.trim_end_matches('/') {
        "" => atlas.name.clone(),
        path => path.to_owned(),
    };
    // Code whose file is not in the atlas, such as one a trail file leaves out.
    let mut other = Part {
        name: "other files".to_owned(),
        nodes: HashSet::new(),
    };
    let mut parts: Vec<Part> = modules
        .iter()
        .map(|m| Part {
            name: name(&m.path),
            nodes: HashSet::new(),
        })
        .collect();
    // How many nodes of each a prompt could list.
    let mut sizes = vec![0; modules.len()];
    for node in graph.nodes() {
        let enriched = nodes.node(&node.id);
        let node = enriched.as_ref().unwrap_or(node);
        let is_listed = is_citeable(node) && is_product_code(node);
        let file = node.file.as_deref();
        if let Some(m) = file.and_then(|f| module.get(f).copied().flatten()) {
            parts[m].nodes.insert(node.id.clone());
            sizes[m] += usize::from(is_listed);
        } else if is_listed {
            other.nodes.insert(node.id.clone());
        }
    }
    let (mut product, mut beside) = (Vec::new(), Vec::new());
    for ((part, size), module) in parts.into_iter().zip(sizes).zip(&modules) {
        if size > 0 && module.aside {
            beside.push(part);
        } else if size > 0 {
            product.push((size, part));
        }
    }
    if !other.nodes.is_empty() {
        beside.push(other);
    }
    let divided = |(size, part): (usize, Part)| {
        if size > MAX_PROMPT_NODES {
            by_area(&part, areas)
        } else {
            vec![part]
        }
    };
    let mut parts: Vec<Part> = product.into_iter().flat_map(divided).collect();
    if !beside.is_empty() {
        let names: Vec<&str> = beside.iter().take(5).map(|p| p.name.as_str()).collect();
        parts.push(Part {
            name: names.join(", "),
            nodes: beside.iter().flat_map(|p| p.nodes.clone()).collect(),
        });
    }
    parts
}

/// The nodes of `part` in each of `areas`, and as the last those in none.
fn by_area(part: &Part, areas: &[Part]) -> Vec<Part> {
    let mut area_of: HashMap<&NodeId, usize> = HashMap::new();
    for (i, area) in areas.iter().enumerate() {
        for id in area.nodes.iter().filter(|id| part.nodes.contains(id)) {
            area_of.entry(id).or_insert(i);
        }
    }
    let mut pieces: BTreeMap<usize, HashSet<NodeId>> = BTreeMap::new();
    for id in &part.nodes {
        let area = area_of.get(id).copied().unwrap_or(areas.len());
        pieces.entry(area).or_default().insert(id.clone());
    }
    let named = pieces.into_iter().map(|(area, nodes)| Part {
        name: match areas.get(area) {
            Some(area) => format!("{} ({})", part.name, area.name),
            None => part.name.clone(),
        },
        nodes,
    });
    named.collect()
}

/// What the merge call is shown: the domains found part by part, the nodes
/// they cite and the edges between nodes of different domains.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeInput {
    /// The repository lines of the whole input.
    pub repo: Vec<String>,
    /// One line per domain: `key | name | summary | node ids`.
    pub domains: Vec<String>,
    /// One line per node a domain cites.
    pub nodes: Vec<String>,
    /// One line per edge between nodes of two different domains.
    pub edges: Vec<String>,
}

impl MergeInput {
    /// The merge input for `domains`, found in parts of `whole`.
    pub fn build(whole: &DomainInput, parts: &Parts<'_>, domains: &[Domain]) -> Self {
        Self::of(whole, parts, domains, MAX_PROMPT_NODES)
    }

    /// The merge input with at most `most` nodes.
    fn of(whole: &DomainInput, parts: &Parts<'_>, domains: &[Domain], most: usize) -> Self {
        let mut owner: HashMap<&NodeId, &DomainId> = HashMap::new();
        for d in domains {
            for id in &d.entities {
                owner.entry(id).or_insert(&d.id);
            }
        }
        // As in any prompt, the most connected nodes, of each domain in turn, and
        // past the cap of edges, those between the most connected nodes, not the
        // first ones in id order.
        let mut by_degree: Vec<&NodeId> = owner.keys().copied().collect();
        by_degree.sort_by(|a, b| {
            whole
                .degree
                .get(*b)
                .cmp(&whole.degree.get(*a))
                .then_with(|| a.cmp(b))
        });
        let number: HashMap<&DomainId, usize> = domains.iter().map(|d| &d.id).zip(0..).collect();
        let mut by_degree = crate::modules::take_turns(by_degree, |id| number[owner[id]]);
        by_degree.truncate(most);
        let rank: HashMap<&NodeId, usize> = by_degree
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, i))
            .collect();
        let domain_lines = domains
            .iter()
            .map(|d| {
                let ids = d.entities.iter().filter(|id| rank.contains_key(id));
                let ids: Vec<&str> = ids.map(NodeId::as_str).collect();
                domain_line(d, &ids)
            })
            .collect();
        let mut listed = by_degree;
        listed.sort();
        let node_lines = listed
            .iter()
            .filter_map(|id| {
                parts
                    .nodes
                    .node(id)
                    .or_else(|| parts.graph.node(id).cloned())
            })
            .map(|n| node_line(&n))
            .collect();
        let edges = edge_lines(parts.graph, &rank, |s, t| owner.get(s) != owner.get(t));
        MergeInput {
            repo: whole.repo.clone(),
            domains: domain_lines,
            nodes: node_lines,
            edges,
        }
    }
}

fn merge_request(merge: &MergeInput, options: &BuildOptions) -> Request {
    request(
        prompt::merge_user_prompt(merge),
        prompt::merge_schema(),
        prompt::merge_system_prompt(),
        options,
    )
}

/// The line of a domain in the merge call.
fn domain_line(d: &Domain, ids: &[&str]) -> String {
    let (key, ids) = (key_of(&d.id), ids.join(", "));
    clean_text(&format!("{key} | {} | {} | {ids}", d.name, d.summary.text))
}

/// Checks the merge call's answer against `domains`, as [`validate`] checks
/// a flow, and drops a flow that stays within one domain.
pub(super) fn validate_cross(
    output: &Value,
    domains: &[Domain],
    citeable: &dyn Fn(&NodeId) -> bool,
    ids: &mut Minter,
) -> Validated {
    let mut v = Validated::default();
    let mut unknown = Vec::new();
    let entries = output.get("flows").and_then(Value::as_array);
    let all = flows(
        entries.map(Vec::as_slice).unwrap_or_default(),
        MAX_CROSS_FLOWS,
        &Keys::of(domains),
        citeable,
        &mut unknown,
        ids,
        &mut v.dropped,
    );
    for (index, f) in all.into_iter().enumerate() {
        let first = &f.steps[0].within;
        if f.steps.iter().all(|s| &s.within == first) {
            v.dropped.push(Dropped {
                claim: Claim::Flow(index),
                reason: DropReason::OneDomain,
            });
        } else {
            v.flows.push(f);
        }
    }
    v.unknown = unknown;
    v
}

/// Whether an agent that failed with `e` may answer the same prompt another
/// time: not when the prompt is larger than it takes.
fn may_answer_later(e: &AgentError) -> bool {
    !matches!(e, AgentError::InputTooLarge { .. })
}

/// One request about a part.
struct Job {
    /// Where its answer goes among the others. Half a part comes after what it
    /// was cut from.
    place: Vec<usize>,
    input: DomainInput,
    /// Whether it failed before.
    again: bool,
}

/// What a person is told a part is called.
fn title(input: &DomainInput) -> String {
    let name = input.part.as_deref().unwrap_or("the whole codebase");
    some_of(name.split(", "))
}

/// Asks `provider` about each of `inputs` (parts of `whole`, see
/// [`Parts::inputs`]), as many at a time as `options` allow, and keeps all
/// domains and flows that survive validation. Then it asks which of the domains
/// are one and the same, and for the flows that cross them.
///
/// A part that is too large for the agent is asked about in two halves, and one
/// that got no answer once more at the end. One that then fails is skipped and
/// named in [`Built::failed`]. At a usage limit, without a sign-in, or when [`MAX_FAILED`] in a row got
/// no answer, nothing more is asked. When the
/// agent failed on something, the view's prompt version carries
/// [`PARTIAL_SUFFIX`], so it is built again next time. Fails only when no part
/// gave a domain. Nothing is saved.
pub async fn build_in_parts(
    provider: &dyn Provider,
    whole: &DomainInput,
    inputs: &[DomainInput],
    parts: &Parts<'_>,
    options: &BuildOptions,
    watch: &dyn Watch,
) -> Result<Built, DomainError> {
    let mut queue: VecDeque<Job> = inputs
        .iter()
        .enumerate()
        .map(|(i, input)| Job {
            place: vec![i],
            input: input.clone(),
            again: false,
        })
        .collect();
    // The parts there are, and the requests about them, of which some are made
    // twice.
    let (mut pieces, mut asked) = (queue.len(), queue.len());
    // With the request that brings the answers together.
    let tell = |pieces: usize, asked: usize| watch.known(asked + usize::from(pieces > 1));
    tell(pieces, asked);
    let mut answers: BTreeMap<Vec<usize>, Built> = BTreeMap::new();
    let mut failures: BTreeMap<Vec<usize>, (String, DomainError)> = BTreeMap::new();
    let (mut partial, mut stopped) = (false, false);
    let mut in_a_row = 0;
    let mut running = FuturesUnordered::new();
    loop {
        while !stopped && running.len() < options.at_once() {
            let Some(job) = queue.pop_front() else { break };
            watch.began(&title(&job.input));
            running.push(async move {
                let answer = build(provider, &job.input, options).await;
                (job, answer)
            });
        }
        let Some((job, answer)) = running.next().await else {
            break;
        };
        let name = title(&job.input);
        let error = match answer {
            Ok(built) => {
                let domains = count(built.kept.domains.len(), "domain");
                let flows = count(built.kept.flows.len(), "flow");
                watch.ended(&name, &format!("{domains}, {flows}"), &[]);
                answers.insert(job.place, built);
                in_a_row = 0;
                continue;
            }
            Err(e) => e,
        };
        if let DomainError::Agent(e) = &error {
            if matches!(e, AgentError::InputTooLarge { .. })
                && let Some(halves) = parts.halves(whole, &job.input)
            {
                watch.ended(
                    &name,
                    "too large for the agent, so it is asked about in two halves",
                    &[],
                );
                pieces += 1;
                asked += 2;
                for (i, input) in halves.into_iter().enumerate().rev() {
                    let place = job.place.iter().copied().chain([i]).collect();
                    let again = job.again;
                    queue.push_front(Job {
                        place,
                        input,
                        again,
                    });
                }
                tell(pieces, asked);
                continue;
            }
            // Those that are asked again come one after the other at the end, and say
            // nothing new about the agent.
            in_a_row += usize::from(e.may_pass() && !job.again);
            // At a limit or with no sign-in, the next request would fail like this one.
            let is_final = may_answer_later(e) && !e.may_pass();
            stopped |= is_final || in_a_row >= MAX_FAILED;
            // The agent may answer next time; an answer that cited nothing, or a
            // prompt it cannot take, would most likely fail again.
            if may_answer_later(e) {
                if !stopped && !job.again && e.may_pass() {
                    watch.ended(
                        &name,
                        &format!("no answer ({e}), so it is asked again later"),
                        &[],
                    );
                    asked += 1;
                    tell(pieces, asked);
                    queue.push_back(Job { again: true, ..job });
                    continue;
                }
                partial = true;
            }
        }
        if let DomainError::NothingCited { .. } = error {
            in_a_row = 0;
        }
        watch.ended(&name, &format!("no answer: {error}"), &[]);
        failures.insert(job.place, (name, error));
    }
    partial |= !queue.is_empty();

    let mut found = Found::default();
    for built in answers.into_values() {
        found.add(built);
    }
    let mut failed: Vec<String> = failures
        .values()
        .map(|(name, e)| format!("{name}: {e}"))
        .collect();
    if found.domains.is_empty() {
        let first = failures.into_values().next().map(|(_, e)| e);
        return Err(first.unwrap_or_else(|| DomainError::NothingCited {
            provider: provider.id().to_owned(),
        }));
    }
    if !stopped && pieces > 1 && found.domains.len() >= 2 {
        let together = found.bring_together(provider, whole, parts, options, watch);
        for e in together.await {
            partial |= may_answer_later(&e);
            failed.push(format!("flows across parts: {e}"));
        }
    }
    let mut seen = HashSet::new();
    found.unknown.retain(|id: &NodeId| seen.insert(id.clone()));
    let prompt_version = if partial {
        format!("{PROMPT_VERSION}{PARTIAL_SUFFIX}")
    } else {
        PROMPT_VERSION.to_owned()
    };
    Ok(Built {
        kept: Kept {
            format: KEPT_FORMAT,
            graph_hash: whole.graph_hash.clone(),
            prompt_version,
            provider: provider.id().to_owned(),
            domains: found.domains,
            flows: found.flows,
        },
        dropped: found.dropped,
        unknown: found.unknown,
        save_error: None,
        parts: if pieces > 1 { pieces } else { 0 },
        failed,
    })
}

/// What all parts gave.
#[derive(Default)]
struct Found {
    ids: Minter,
    domains: Vec<Domain>,
    /// Where the domain of each name is, in lower case, while parts are added.
    by_name: HashMap<String, usize>,
    flows: Vec<DomainFlow>,
    dropped: Vec<Dropped>,
    unknown: Vec<NodeId>,
}

impl Found {
    /// Adds what one part gave. A domain that an earlier part found under the
    /// same name is that one.
    fn add(&mut self, built: Built) {
        let mut renamed: HashMap<DomainId, DomainId> = HashMap::new();
        for mut d in built.kept.domains {
            let name = d.name.to_lowercase();
            if let Some(&same) = self.by_name.get(&name) {
                let same = &mut self.domains[same];
                renamed.insert(d.id, same.id.clone());
                d.entities.retain(|e| !same.entities.contains(e));
                same.entities.extend(d.entities);
                continue;
            }
            let id = DomainId::from(self.ids.mint("domain", &d.name));
            renamed.insert(std::mem::replace(&mut d.id, id.clone()), id);
            self.by_name.insert(name, self.domains.len());
            self.domains.push(d);
        }
        for mut f in built.kept.flows {
            f.steps.retain_mut(|s| {
                let id = renamed.get(&s.within);
                id.is_some_and(|id| {
                    s.within = id.clone();
                    true
                })
            });
            if !f.steps.is_empty() {
                f.id = FlowId::from(self.ids.mint("flow", &f.name));
                self.flows.push(f);
            }
        }
        self.dropped.extend(built.dropped);
        self.unknown.extend(built.unknown);
    }

    /// Asks which domains are one and the same and for the flows across them.
    /// So many domains that one request cannot name them are first joined some
    /// at a time. Gives the requests that got no answer; what the others said counts.
    async fn bring_together(
        &mut self,
        provider: &dyn Provider,
        whole: &DomainInput,
        parts: &Parts<'_>,
        options: &BuildOptions,
        watch: &dyn Watch,
    ) -> Vec<AgentError> {
        const NAME: &str = "Flows across the parts";
        let mut failed = Vec::new();
        for _ in 0..MAX_ROUNDS {
            let before = self.domains.len();
            if before <= MAX_MERGED {
                break;
            }
            failed = self.join_some(provider, whole, options, watch).await;
            let limit = |e: &AgentError| matches!(e, AgentError::LimitReached { .. });
            if failed.iter().any(limit) {
                return failed;
            }
            if self.domains.len() == before || !failed.is_empty() {
                break;
            }
        }
        watch.began(NAME);
        // The best connected, when there are still more than one request names.
        let weight = |d: &Domain| -> usize {
            let degrees = d.entities.iter().filter_map(|id| whole.degree.get(id));
            degrees.sum()
        };
        let cut = |some: &mut Vec<Domain>, most: usize| {
            if some.len() > most {
                some.sort_by_cached_key(|d| std::cmp::Reverse(weight(d)));
                some.truncate(most);
            }
        };
        let mut some = self.domains.clone();
        cut(&mut some, MAX_MERGED);
        let mut most = MAX_PROMPT_NODES;
        let answer = loop {
            let merge = MergeInput::of(whole, parts, &some, most);
            match provider.complete(merge_request(&merge, options)).await {
                Err(AgentError::InputTooLarge { .. }) if most > 1 => {
                    most /= 2;
                    cut(&mut some, most.max(2));
                }
                answer => break answer,
            }
        };
        let answer = match answer {
            Ok(answer) => answer,
            Err(e) => {
                watch.ended(NAME, &format!("no answer: {e}"), &[]);
                failed.push(e);
                return failed;
            }
        };
        let cite = |id: &NodeId| whole.citeable(id);
        let v = validate_cross(&answer.output, &self.domains, &cite, &mut self.ids);
        let across = v.flows.len();
        self.flows.extend(v.flows);
        self.dropped.extend(v.dropped);
        self.unknown.extend(v.unknown);
        let joined = self.join(&answer.output);
        let outcome = format!("{}, {joined} joined", count(across, "flow"));
        let more = self.domains.len() + joined - some.len();
        let left_out = (more > 0).then(|| {
            let more = count(more, "domain");
            format!("{more} with the fewest links, which there was no room to compare")
        });
        watch.ended(NAME, &outcome, left_out.as_slice());
        failed
    }

    /// Joins the domains that are the same, asking about some at a time. Those
    /// with like names are asked about together. Gives the requests that got no
    /// answer.
    async fn join_some(
        &mut self,
        provider: &dyn Provider,
        whole: &DomainInput,
        options: &BuildOptions,
        watch: &dyn Watch,
    ) -> Vec<AgentError> {
        const NAME: &str = "Domains found twice";
        self.domains
            .sort_by_cached_key(|d| (d.name.to_lowercase(), d.id.clone()));
        // Nothing when it was not asked, since the ones before it got no answer.
        let stopped = Cell::new(false);
        let ask = async |some: Vec<String>| {
            if stopped.get() {
                return None;
            }
            let merge = MergeInput {
                repo: whole.repo.clone(),
                domains: some,
                nodes: Vec::new(),
                edges: Vec::new(),
            };
            watch.began(NAME);
            let answer = provider.complete(merge_request(&merge, options)).await;
            watch.ended(NAME, if answer.is_ok() { "done" } else { "no answer" }, &[]);
            if answer.as_ref().is_err_and(may_answer_later) {
                stopped.set(true);
            }
            Some((merge.domains, answer))
        };
        let lines: Vec<String> = self.domains.iter().map(|d| domain_line(d, &[])).collect();
        let mut left: Vec<Vec<String>> = lines.chunks(MAX_MERGED).map(<[_]>::to_vec).collect();
        let mut failed = Vec::new();
        while !left.is_empty() {
            let answers = futures_util::stream::iter(std::mem::take(&mut left));
            let answers = answers.map(&ask).buffered(options.at_once());
            let answers: Vec<_> = answers.collect().await;
            for (some, answer) in answers.into_iter().flatten() {
                match answer {
                    Ok(answer) => {
                        self.join(&answer.output);
                    }
                    // Fewer of them, as long as there are two to compare.
                    Err(AgentError::InputTooLarge { .. }) if some.len() > 3 => {
                        left.extend(some.chunks(some.len().div_ceil(2)).map(<[_]>::to_vec));
                    }
                    Err(e) => failed.push(e),
                }
            }
        }
        failed
    }

    /// Joins the domains that `answer` says are the same, and says how many are
    /// gone. A key that does not exist or was used before does not count.
    fn join(&mut self, answer: &Value) -> usize {
        let before = self.domains.len();
        let entries = answer.get("joined").and_then(Value::as_array);
        let mut into: HashMap<DomainId, DomainId> = HashMap::new();
        for entry in entries.into_iter().flatten() {
            let keys = entry.get("keys").and_then(Value::as_array);
            let keys = keys.into_iter().flatten().filter_map(Value::as_str);
            let mut same: Vec<usize> = Vec::new();
            for key in keys {
                let at = self.domains.iter().position(|d| key_of(&d.id) == key);
                let new = at
                    .filter(|&at| !same.contains(&at) && !into.contains_key(&self.domains[at].id));
                same.extend(new);
            }
            let [first, others @ ..] = same.as_slice() else {
                continue;
            };
            if others.is_empty() {
                continue;
            }
            let id = self.domains[*first].id.clone();
            // The entities of all, the most central of each first.
            let of = same.iter().enumerate();
            let of = of.flat_map(|(n, &d)| self.domains[d].entities.iter().map(move |e| (n, e)));
            let mut seen = HashSet::new();
            let of: Vec<_> = of.filter(|(_, e)| seen.insert(*e)).collect();
            let entities = modules::take_turns(of, |(n, _)| *n);
            let entities = entities.into_iter().map(|(_, e)| e.clone()).collect();
            let text = |field: &str, most: usize| {
                let text = entry.get(field).and_then(Value::as_str)?;
                short_text(text, most).ok()
            };
            let (name, summary) = (
                text("name", MAX_NAME_CHARS),
                text("summary", MAX_TEXT_CHARS),
            );
            for &d in &same {
                into.insert(self.domains[d].id.clone(), id.clone());
            }
            let domain = &mut self.domains[*first];
            domain.entities = entities;
            domain.name = name.unwrap_or_else(|| domain.name.clone());
            if let Some(summary) = summary {
                domain.summary.text = summary;
            }
        }
        self.domains
            .retain(|d| into.get(&d.id).is_none_or(|id| *id == d.id));
        for step in self.flows.iter_mut().flat_map(|f| &mut f.steps) {
            if let Some(id) = into.get(&step.within) {
                step.within = id.clone();
            }
        }
        before - self.domains.len()
    }
}
