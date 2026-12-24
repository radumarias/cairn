//! Layers, their order from top to bottom, and the groups inside each.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use cairn_core::AreaId;
use cairn_core::atlas::{AtlasFile, AtlasGroup, AtlasLayer, AtlasLinks};

use super::Input;
use super::text::sentence;

/// What the trail files say about the map.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// The layers. Empty to make them from the areas.
    pub layers: Vec<LayerPlan>,
    /// Files that are not on the map, as [`LayerPlan::paths`] names them.
    pub leave_out: Vec<String>,
}

impl Plan {
    pub(super) fn leaves_out(&self, file: &str) -> bool {
        self.leave_out.iter().any(|p| covers(p, file))
    }
}

/// A layer a trail file names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerPlan {
    /// Its id, unique in the plan.
    pub id: String,
    /// Its name.
    pub title: String,
    /// What is in it, in one sentence.
    pub summary: String,
    /// How far down it stands.
    pub row: u32,
    /// The files in it: a path that ends with `/` stands for everything below
    /// it, the empty path for every file, and any other for one file. A file is
    /// in the first layer that has it.
    pub paths: Vec<String>,
}

/// Whether a path of a [`LayerPlan`] names `file`.
pub(crate) fn covers(path: &str, file: &str) -> bool {
    if path.is_empty() || path.ends_with('/') {
        file.starts_with(path)
    } else {
        file == path
    }
}

/// Puts each file into a layer and a group, and gives both.
pub(super) fn assign(
    input: &Input<'_>,
    files: &mut [AtlasFile],
    links: &AtlasLinks,
) -> (Vec<AtlasLayer>, Vec<AtlasGroup>) {
    let mut layers = if input.plan.layers.is_empty() {
        from_areas(input, files, links)
    } else {
        from_plan(&input.plan.layers, files)
    };
    // A layer no file is in says nothing, and the files after it move up.
    let used: BTreeSet<u32> = files.iter().map(|f| f.layer).collect();
    let moved: HashMap<u32, u32> = used.iter().copied().zip(0..).collect();
    let mut n = 0;
    layers.retain(|_| {
        n += 1;
        used.contains(&(n - 1))
    });
    let rows: BTreeSet<u32> = layers.iter().map(|l| l.row).collect();
    for layer in &mut layers {
        layer.row = index(rows.iter().take_while(|r| **r < layer.row).count());
    }
    for file in files.iter_mut() {
        file.layer = moved[&file.layer];
    }
    let groups = groups(files, &layers);
    (layers, groups)
}

/// The layer of the files that nothing else has a place for. It stands below
/// all others.
fn the_rest(layers: &[AtlasLayer], summary: &str) -> AtlasLayer {
    AtlasLayer {
        id: "rest".to_owned(),
        title: "Everything else".to_owned(),
        summary: summary.to_owned(),
        row: layers
            .iter()
            .map(|l| l.row.saturating_add(1))
            .max()
            .unwrap_or(0),
        area: None,
    }
}

fn from_plan(plan: &[LayerPlan], files: &mut [AtlasFile]) -> Vec<AtlasLayer> {
    for file in files {
        let of = |l: &LayerPlan| l.paths.iter().any(|p| covers(p, &file.path));
        file.layer = index(plan.iter().position(of).unwrap_or(plan.len()));
    }
    let mut layers: Vec<AtlasLayer> = plan
        .iter()
        .map(|l| AtlasLayer {
            id: l.id.clone(),
            title: l.title.clone(),
            summary: l.summary.clone(),
            row: l.row,
            area: None,
        })
        .collect();
    layers.push(the_rest(&layers, "Files that no layer names."));
    layers
}

fn from_areas(input: &Input<'_>, files: &mut [AtlasFile], links: &AtlasLinks) -> Vec<AtlasLayer> {
    let areas = &input.areas.areas;
    let number: HashMap<&AreaId, u32> = areas.iter().map(|a| &a.id).zip(0..).collect();
    let rest = index(areas.len());
    // A file is in the area of its node, or of any symbol in it.
    let area_of = |file: &AtlasFile| {
        let mut ids = file.node.iter().chain(file.symbols.iter().map(|s| &s.id));
        ids.find_map(|id| input.areas.area_of(id))
            .and_then(|area| number.get(&area.id).copied())
    };
    let known: Vec<Option<u32>> = files.iter().map(area_of).collect();
    // One that is in none stands with the files around it, when all of those
    // are in one area: the `README.md` of a package, say. The top of the
    // repository is around everything and so says nothing.
    let mut around: HashMap<&str, BTreeSet<u32>> = HashMap::new();
    for (file, area) in files.iter().zip(&known) {
        let Some(area) = area else { continue };
        let mut dir = file.path.as_str();
        while let Some((above, _)) = dir.rsplit_once('/') {
            around.entry(above).or_default().insert(*area);
            dir = above;
        }
    }
    let near = |file: &AtlasFile| {
        let mut dir = file.path.as_str();
        while let Some((above, _)) = dir.rsplit_once('/') {
            if let Some(areas) = around.get(above) {
                return (areas.len() == 1).then(|| areas.first().copied()).flatten();
            }
            dir = above;
        }
        None
    };
    let layer: Vec<u32> = files
        .iter()
        .zip(&known)
        .map(|(file, area)| area.or_else(|| near(file)).unwrap_or(rest))
        .collect();
    for (file, layer) in files.iter_mut().zip(layer) {
        file.layer = layer;
    }

    let rows = rows(areas.len(), files, links);
    let mut ids = BTreeSet::new();
    let mut layers: Vec<AtlasLayer> = areas
        .iter()
        .zip(rows)
        .map(|(area, row)| {
            let repo = input
                .hierarchy
                .is_system()
                .then(|| input.areas.repo_of(&area.id))
                .flatten()
                .and_then(|id| input.hierarchy.get(id))
                .map(|repo| repo.label.as_str());
            // A folder's path stays as it is written on disk.
            let words = area.name.chars().all(|c| c.is_alphabetic() || c == ' ');
            let title = if words {
                capital(&area.name)
            } else {
                area.name.clone()
            };
            AtlasLayer {
                id: unique(&mut ids, slug(&area.name)),
                title: match repo {
                    Some(repo) => format!("{title} in {repo}"),
                    None => title,
                },
                summary: area
                    .summary
                    .as_ref()
                    .map_or(String::new(), |s| described(&area.name, &s.text)),
                row,
                area: Some(area.id.clone()),
            }
        })
        .collect();
    layers.push(the_rest(&layers, "Files that belong to no area."));
    layers
}

/// The row of each layer: a layer that uses another stands above it. Of two
/// that use each other, the one that uses more is the user. A ring of layers
/// cannot be put in order, so the search stops after one round per layer.
fn rows(layers: usize, files: &[AtlasFile], links: &AtlasLinks) -> Vec<u32> {
    let of_symbol: Vec<u32> = files
        .iter()
        .flat_map(|f| f.symbols.iter().map(|_| f.layer))
        .collect();
    let layer = |end: i32| match usize::try_from(end) {
        Ok(symbol) => of_symbol[symbol] as usize,
        Err(_) => files[(-1 - end).unsigned_abs() as usize].layer as usize,
    };
    let mut uses = vec![vec![0_u32; layers]; layers];
    for (a, b) in links.source.iter().zip(&links.target) {
        let (a, b) = (layer(*a), layer(*b));
        if a != b && a < layers && b < layers {
            uses[a][b] += 1;
        }
    }
    let mut row = vec![0_u32; layers];
    for _ in 0..layers {
        for a in 0..layers {
            for b in 0..layers {
                if uses[a][b] > uses[b][a] {
                    row[b] = row[b].max((row[a] + 1).min(index(layers)));
                }
            }
        }
    }
    row
}

/// The groups of every layer: its files by folder, named by what is left of
/// the path below what the whole layer shares.
fn groups(files: &mut [AtlasFile], layers: &[AtlasLayer]) -> Vec<AtlasGroup> {
    let mut out = Vec::new();
    for layer in 0..index(layers.len()) {
        let own: Vec<usize> = (0..files.len())
            .filter(|&i| files[i].layer == layer)
            .collect();
        let shared = shared_dir(own.iter().map(|&i| files[i].path.as_str()));
        let mut by_key: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for i in own {
            let dirs = dirs(&files[i].path);
            by_key
                .entry(key(&dirs[shared.len()..]))
                .or_default()
                .push(i);
        }
        let top = shared.last().cloned();
        for (key, members) in by_key {
            let path = shared_dir(members.iter().map(|&i| files[i].path.as_str())).join("/");
            let title = match (key.is_empty(), &top) {
                (false, _) => key,
                (true, Some(folder)) => folder.clone(),
                (true, None) => "Top folder".to_owned(),
            };
            for i in members {
                files[i].group = index(out.len());
            }
            out.push(AtlasGroup { layer, title, path });
        }
    }
    out
}

fn dirs(path: &str) -> Vec<&str> {
    let mut segments: Vec<&str> = path.split('/').collect();
    segments.pop();
    segments
}

/// The folders all `paths` lie in.
fn shared_dir<'a>(mut paths: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut shared = paths.next().map(dirs).unwrap_or_default();
    for path in paths {
        let same = shared.iter().zip(dirs(path)).take_while(|(a, b)| *a == b);
        let same = same.count();
        shared.truncate(same);
    }
    shared.into_iter().map(str::to_owned).collect()
}

/// The first two folders that say something: `src` between two others does not.
fn key(dirs: &[&str]) -> String {
    let telling = dirs
        .iter()
        .enumerate()
        .take(3)
        .filter(|(i, d)| !(**d == "src" && *i > 0 && dirs.len() > i + 1));
    telling
        .map(|(_, d)| *d)
        .take(2)
        .collect::<Vec<_>>()
        .join("/")
}

/// An area's summary without the name it opens with, since the layer's title
/// says it, as a sentence.
fn described(name: &str, summary: &str) -> String {
    let text = summary
        .strip_prefix(name)
        .and_then(|rest| rest.strip_prefix(':'))
        .unwrap_or(summary)
        .trim()
        .replace("; ", ", ");
    let mut text = capital(&text);
    if !text.is_empty() && !text.ends_with(['.', '!', '?', '…']) {
        text.push('.');
    }
    sentence(&text).unwrap_or(text)
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn slug(name: &str) -> String {
    let words = name.split(|c: char| !c.is_alphanumeric());
    let words: Vec<String> = words
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    if words.is_empty() {
        "layer".to_owned()
    } else {
        words.join("-")
    }
}

fn unique(taken: &mut BTreeSet<String>, id: String) -> String {
    let mut out = id.clone();
    let mut n = 2;
    while out == "rest" || !taken.insert(out.clone()) {
        out = format!("{id}-{n}");
        n += 1;
    }
    out
}

fn index(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}
