//! What is found when a codebase that no single request can show is read in
//! batches, before the chapters are planned.

use std::collections::{HashMap, HashSet};

use super::answer::{FlowPlan, ModuleText, Place, Subject, SurveyText};
use super::blocks::Blocks;
use super::ground::Ground;
use super::{MAX_KEYS, Material, ROOM, prompt, slug};
use crate::modules;

/// How many percent of the room of a request the files have: of the one that
/// plans the chapters, and of one that reads a batch.
pub(super) const PLAN_FILES: usize = 50;
const BATCH_FILES: usize = 70;

/// Some of the files, that one request shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Batch {
    /// The files, by their numbers.
    pub files: Vec<usize>,
    /// What its answer is kept under: the hash of what the agent is shown.
    pub key: String,
}

impl Batch {
    fn new(material: &Material<'_>, ground: &Ground<'_>, files: Vec<usize>) -> Self {
        let shown = prompt::batch(material, ground, &files, ROOM);
        let key = blake3::hash(shown.as_bytes()).to_hex().to_string();
        Self { files, key }
    }

    /// The code of the product in the order of its files, in as few batches as
    /// can show each file with what is in it. None when the request that plans
    /// the chapters can show them all.
    pub fn all(material: &Material<'_>, ground: &Ground<'_>) -> Vec<Self> {
        let blocks = Blocks::new(material, ground, ROOM);
        let files = (0..ground.atlas.files.len()).filter(|&f| ground.is_told(f));
        let sized: Vec<(usize, usize)> = files.map(|f| (f, blocks.file_bytes(f))).collect();
        let bytes: usize = sized.iter().map(|(_, bytes)| bytes).sum();
        if bytes <= ROOM / 100 * PLAN_FILES {
            return Vec::new();
        }
        let mut batches: Vec<(usize, Vec<usize>)> = Vec::new();
        for (f, bytes) in sized {
            match batches.last_mut() {
                Some((of, files)) if *of + bytes <= ROOM / 100 * BATCH_FILES => {
                    *of += bytes;
                    files.push(f);
                }
                _ => batches.push((bytes, vec![f])),
            }
        }
        let batches = batches.into_iter();
        batches
            .map(|(_, files)| Self::new(material, ground, files))
            .collect()
    }

    /// It in two halves, or `None` when it is a single file.
    pub fn halves(&self, material: &Material<'_>, ground: &Ground<'_>) -> Option<[Self; 2]> {
        let (a, b) = self.files.split_at(self.files.len() / 2);
        let half = |files: &[usize]| Self::new(material, ground, files.to_vec());
        (!a.is_empty()).then(|| [half(a), half(b)])
    }
}

/// What was found in all batches.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Found {
    /// What each module is, by its path.
    pub modules: HashMap<String, String>,
    /// The flows, with the ids `c1`, `c2` and so on. The first of each batch come
    /// before the second of any.
    pub flows: Vec<FlowPlan>,
    pub ideas: Vec<Subject>,
}

impl Found {
    /// The notes about all batches, in their order.
    pub fn of<'n>(notes: impl Iterator<Item = &'n SurveyText> + Clone) -> Self {
        let mut found = Self::default();
        for ModuleText {
            path,
            title,
            summary,
        } in notes.clone().flat_map(|n| &n.modules)
        {
            let says = format!("{title}: {summary}");
            let of = found.modules.entry(path.clone()).or_default();
            // A large module is in several batches.
            if !of.is_empty() {
                of.push(' ');
            }
            of.push_str(&says);
        }
        let numbered = notes.enumerate();
        let flows = numbered
            .clone()
            .flat_map(|(n, s)| s.flows.iter().map(move |f| (n, f)));
        let mut keys = HashSet::new();
        let flows = flows.filter(|(_, f)| keys.insert(&f.key));
        let flows = modules::take_turns(flows.collect(), |(n, _)| *n);
        found.flows = (1..)
            .zip(flows)
            .map(|(id, (_, f))| FlowPlan {
                id: format!("c{id}"),
                ..f.clone()
            })
            .collect();
        let ideas = numbered.flat_map(|(n, s)| s.ideas.iter().map(move |i| (n, i)));
        let ideas = modules::take_turns(ideas.collect(), |(n, _)| *n);
        found.ideas = ideas.into_iter().map(|(_, i)| i.clone()).collect();
        found
    }

    /// Adds to the flows that were planned those found that none of them stands
    /// for, and to each of them the code of what it stands for. `taken` are the
    /// ids that no flow can have. Two of one title are the same flow when a file of
    /// their code is, and else get the names of their modules.
    pub fn complete(
        &self,
        flows: &mut Vec<FlowPlan>,
        mut taken: HashSet<String>,
        ground: &Ground<'_>,
    ) {
        taken.extend(flows.iter().map(|f| f.id.clone()));
        let mut told = HashSet::new();
        for flow in flows.iter_mut() {
            for found in self.flows.iter().filter(|c| flow.found.contains(&c.id)) {
                told.insert(&found.id);
                for place in &found.key {
                    if flow.key.len() < MAX_KEYS && !flow.key.contains(place) {
                        flow.key.push(place.clone());
                    }
                }
            }
        }
        let files = |f: &FlowPlan| -> Vec<String> { f.key.iter().map(|p| p.f.clone()).collect() };
        let mut keys: HashSet<Vec<Place>> = flows.iter().map(|f| f.key.clone()).collect();
        // The files of the flows of each title.
        let mut titles: HashMap<String, HashSet<String>> = HashMap::new();
        for flow in flows.iter() {
            let of = titles.entry(flow.title.to_lowercase()).or_default();
            of.extend(files(flow));
        }
        for found in self.flows.iter().filter(|c| !told.contains(&c.id)) {
            let known = titles.get(&found.title.to_lowercase());
            let is_same = known.is_some_and(|known| files(found).iter().any(|f| known.contains(f)));
            if is_same || !keys.insert(found.key.clone()) {
                continue;
            }
            let module = found.key.first().and_then(|p| ground.module_name(&p.f));
            let title = match module.filter(|_| known.is_some()) {
                Some(module) => format!("{} ({module})", found.title),
                None => found.title.clone(),
            };
            let of = titles.entry(found.title.to_lowercase()).or_default();
            of.extend(files(found));
            flows.push(FlowPlan {
                id: free_id(&slug(&title), &mut taken),
                title,
                further: true,
                ..found.clone()
            });
        }
    }
}

/// `id`, with a number when it is taken. It is taken from then on.
pub(super) fn free_id(id: &str, taken: &mut HashSet<String>) -> String {
    let id = if id.is_empty() { "flow" } else { id };
    let numbered = (2..).map(|n| {
        let end = format!("-{n}");
        let begin = &id[..id.len().min(super::MAX_SLUG - end.len())];
        format!("{}{end}", begin.trim_end_matches('-'))
    });
    let mut ids = std::iter::once(id.to_owned()).chain(numbered);
    let free = ids.find(|id| !taken.contains(id)).unwrap_or_default();
    taken.insert(free.clone());
    free
}
