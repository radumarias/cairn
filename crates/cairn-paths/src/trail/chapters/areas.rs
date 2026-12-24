//! The lay of the land: the areas and which one leans on which.

use std::collections::BTreeSet;

use cairn_core::trail::{Chapter, QuestionKind, Stack, StackPart, StackUse, StageKind};
use cairn_core::{AreaId, PathKind, SlotKind};

use super::{Maker, chapter as blank_chapter, minutes, stop};
use crate::trail::index::{Index, Link};
use crate::trail::questions::blank;
use crate::trail::words::{capital, code, count, kind, list, number, slug};

/// How many of an area's symbols a stop names.
const MOST_HUBS: usize = 3;

/// The links between the layers.
pub(in crate::trail) struct Land {
    /// The layers that are areas.
    areas: Vec<usize>,
    /// How many links go from one layer to another.
    links: Vec<Vec<usize>>,
    /// The first of them.
    first: Vec<Vec<Option<Link>>>,
}

impl Land {
    pub fn of(index: &Index<'_>) -> Self {
        let layers = &index.atlas.layers;
        let mut land = Self {
            areas: (0..layers.len())
                .filter(|&l| layers[l].area.is_some())
                .collect(),
            links: vec![vec![0; layers.len()]; layers.len()],
            first: vec![vec![None; layers.len()]; layers.len()],
        };
        for (f, file) in index.atlas.files.iter().enumerate() {
            let a = file.layer as usize;
            for n in index.uses(f) {
                let b = index.file(n.file).layer as usize;
                if a != b {
                    land.links[a][b] += n.count;
                    land.first[a][b].get_or_insert(n.first);
                }
            }
        }
        land
    }

    /// The layers `l` uses, most of all first. Of two that use each other, the
    /// one that uses more is the user.
    fn uses(&self, l: usize) -> Vec<usize> {
        let mut used: Vec<usize> = (0..self.links.len())
            .filter(|&b| self.links[l][b] > self.links[b][l])
            .collect();
        used.sort_by_key(|&b| std::cmp::Reverse(self.links[l][b]));
        used
    }

    fn used_by(&self, l: usize) -> Vec<usize> {
        (0..self.links.len())
            .filter(|&a| self.links[a][l] > self.links[l][a])
            .collect()
    }

    /// The layers that use `l` as much as it uses them.
    fn on_a_par(&self, l: usize) -> Vec<usize> {
        (0..self.links.len())
            .filter(|&a| self.links[a][l] > 0 && self.links[a][l] == self.links[l][a])
            .collect()
    }

    /// The layers that `l` uses less than they use it.
    fn uses_a_little(&self, l: usize) -> Vec<usize> {
        (0..self.links.len())
            .filter(|&b| self.links[l][b] > 0 && self.links[l][b] < self.links[b][l])
            .collect()
    }

    /// Whether anything in another layer uses something in `l`.
    fn is_used(&self, l: usize) -> bool {
        self.links.iter().any(|row| row[l] > 0)
    }

    pub fn stack(&self, index: &Index<'_>) -> Option<Stack> {
        if self.areas.len() < 2 {
            return None;
        }
        let layers = &index.atlas.layers;
        let parts = self.areas.iter().map(|&l| StackPart {
            id: layers[l].id.clone(),
            title: layers[l].title.clone(),
            summary: layers[l].summary.clone(),
            paths: prefixes(index, l),
            words: Vec::new(),
        });
        let uses = self.areas.iter().flat_map(|&a| {
            self.uses(a)
                .into_iter()
                .filter(|b| self.areas.contains(b))
                .map(move |b| StackUse {
                    from: layers[a].id.clone(),
                    to: layers[b].id.clone(),
                })
        });
        Some(Stack {
            noun: "part".to_owned(),
            parts: parts.collect(),
            uses: uses.collect(),
        })
    }
}

/// The shortest beginnings of paths that name every file of a layer and no
/// other.
fn prefixes(index: &Index<'_>, layer: usize) -> Vec<String> {
    let files = &index.atlas.files;
    let foreign: BTreeSet<&str> = files
        .iter()
        .filter(|f| f.layer as usize != layer)
        .flat_map(|f| f.path.match_indices('/').map(|(i, _)| &f.path[..=i]))
        .collect();
    let own = files.iter().filter(|f| f.layer as usize == layer);
    let named: BTreeSet<String> = own
        .map(|f| {
            let mut dirs = f.path.match_indices('/').map(|(i, _)| &f.path[..=i]);
            dirs.find(|d| !foreign.contains(d))
                .unwrap_or(&f.path)
                .to_owned()
        })
        .collect();
    named.into_iter().collect()
}

pub(super) fn chapter(m: &mut Maker<'_>, land: &Land) -> Option<Chapter> {
    if land.areas.len() < 2 {
        return None;
    }
    let index = m.index;
    let layers = &index.atlas.layers;
    // The areas in the order of the Orientation paths. In a system the first
    // of them goes through the repositories, whose steps are no areas.
    let steps = m
        .input
        .paths
        .iter()
        .filter(|p| p.kind == PathKind::Orientation)
        .flat_map(|p| &p.steps)
        .filter(|s| s.slot.kind == SlotKind::Area);
    let mut order: Vec<usize> = Vec::new();
    for step in steps {
        let id = AreaId::new(step.slot.id.clone());
        let layer = layers.iter().position(|l| l.area.as_ref() == Some(&id));
        if let Some(l) = layer.filter(|l| !order.contains(l)) {
            order.push(l);
        }
    }
    // The graph misses a link now and then. What the code names is not said to
    // be unused, and neither is the layer that names it called a wrong answer.
    let naming = index.layers_naming();
    let names = |a: usize, b: usize| a != b && naming[a][b];
    let is_named = |l: usize| (0..layers.len()).any(|a| names(a, l));
    let title = |l: usize| format!("**{}**", layers[l].title);
    let titles = |of: &[usize]| list(&of.iter().map(|&l| title(l)).collect::<Vec<_>>());

    let mut stops = Vec::new();
    for &l in &order {
        let files: Vec<usize> = (0..index.atlas.files.len())
            .filter(|&f| index.file(f).layer as usize == l)
            .collect();
        let area = m
            .input
            .areas
            .areas
            .iter()
            .find(|a| Some(&a.id) == layers[l].area.as_ref())?;
        let hubs: Vec<usize> = area
            .hubs
            .iter()
            .filter_map(|h| index.find(h))
            .filter(|&s| !index.is_test(s) && index.is_named(s))
            .take(MOST_HUBS)
            .collect();
        let (uses, used_by, par) = (land.uses(l), land.used_by(l), land.on_a_par(l));

        let mut body = Vec::new();
        let parts = if hubs.is_empty() {
            let them = if files.len() == 1 { "it" } else { "them" };
            let mut text = format!("{} {{1}}.", capital(&count(files.len(), "file")));
            if !land.is_used(l) {
                text.push_str(&if is_named(l) {
                    format!(" The graph has no link to {them} from another part.")
                } else {
                    format!(" Nothing else uses what is in {them}.")
                });
            }
            body.push(text);
            files
                .last()
                .map(|&f| index.at_file(f, "the whole file"))
                .into_iter()
                .collect()
        } else {
            let names: Vec<String> = hubs
                .iter()
                .zip(1..)
                .map(|(&s, n)| format!("{} {{{n}}}", code(&index.name(s))))
                .collect();
            body.push(match names.as_slice() {
                [one] => format!("The part used most is {one}."),
                names => format!("The parts used most are {}.", list(names)),
            });
            let what = |s: usize| kind(index.symbol(s).kind, &index.file(index.file_of(s)).path);
            hubs.iter().map(|&s| index.at_symbol(s, what(s))).collect()
        };
        let each = if par.len() == 1 { "" } else { "each of " };
        let both = format!("It and {each}{} use each other", titles(&par));
        let little = land.uses_a_little(l);
        let mut leans = if !uses.is_empty() {
            format!("It uses {}", titles(&uses))
        } else if !par.is_empty() {
            both.clone()
        } else if !little.is_empty() {
            format!(
                "It uses {}, but less than the other way round",
                titles(&little)
            )
        } else if (0..layers.len()).any(|b| names(l, b)) {
            "The graph has no link from it to another part".to_owned()
        } else {
            "It uses nothing else here".to_owned()
        };
        if !used_by.is_empty() {
            let verb = if used_by.len() == 1 { "uses" } else { "use" };
            leans.push_str(&format!(", and {} {verb} it.", titles(&used_by)));
        } else if !land.is_used(l) && !uses.is_empty() {
            leans.push_str(if is_named(l) {
                ". The graph has no link to it from another part."
            } else {
                ". Nothing uses it, so it can change freely."
            });
        } else {
            leans.push('.');
        }
        if !uses.is_empty() && !par.is_empty() {
            leans.push_str(&format!(" {both}."));
        }
        body.push(leans);

        // An area with a second, lesser user has a right answer that the
        // drawing does not show, so it is not asked about.
        let all_drawn = (0..layers.len())
            .all(|a| used_by.contains(&a) || (land.links[a][l] == 0 && !names(a, l)));
        let mut question = None;
        if stops.len() % 2 == 0 && !used_by.is_empty() && all_drawn {
            let (verb, reach) = match used_by.len() {
                1 => ("does", "that area"),
                2 => ("do", "both of them"),
                _ => ("do", "all of them"),
            };
            let mut q = blank(
                QuestionKind::Part,
                format!("Click an area that uses {}.", title(l)),
                format!(
                    "{} {verb}. A change here reaches {reach}.",
                    titles(&used_by)
                ),
            );
            q.hint = Some("Amber marks what uses the selected area.".to_owned());
            q.parts = used_by.iter().map(|&a| layers[a].id.clone()).collect();
            q.proof = used_by
                .iter()
                .take(2)
                .filter_map(|&a| {
                    let link = land.first[a][l]?;
                    let note = format!("{} uses it here", layers[a].title);
                    Some(index.at_link(&link, None, note))
                })
                .collect();
            question = Some(q);
        }
        let free: Vec<usize> = land
            .areas
            .iter()
            .copied()
            .filter(|&a| !land.is_used(a) && !is_named(a))
            .collect();
        let question = question
            .or_else(|| index.ask_where(*hubs.first()?, None))
            .or_else(|| {
                (!free.is_empty() && free.len() < land.areas.len()).then(|| {
                    let mut q = blank(
                        QuestionKind::Part,
                        "Click an area that nothing else uses.".to_owned(),
                        "No other area leans on it, so a change there stays there.".to_owned(),
                    );
                    q.parts = free.iter().map(|&a| layers[a].id.clone()).collect();
                    q
                })
            });

        let id = m.ids.take(format!("g-areas-{}", slug(&layers[l].id)));
        let mut s = stop(id, layers[l].title.clone(), parts);
        s.short.clone_from(&layers[l].summary);
        s.body = body;
        s.part = Some(layers[l].id.clone());
        s.question = question;
        s.minutes = minutes(&s);
        stops.push(s);
    }
    if stops.len() < 2 {
        return None;
    }
    let mut chapter = blank_chapter(
        m.chapter_ids.take("g-areas".to_owned()),
        "The lay of the land".to_owned(),
        format!(
            "Know the {} parts and which one leans on which.",
            number(stops.len())
        ),
        StageKind::Stack,
    );
    chapter.can = vec![
        "Name every part of this codebase".to_owned(),
        "Say what a change to one of them can reach".to_owned(),
    ];
    chapter.stops = stops;
    Some(chapter)
}
