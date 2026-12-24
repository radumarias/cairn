//! The drawings of the whole codebase: the layers of the map, the stack and the
//! big picture.

use std::collections::BTreeSet;

use cairn_core::trail::{Picture, PictureBox, Stack, StackPart, StackUse, longest_match};

use super::super::parse::{BoxDef, PartDef, PictureDef, StackDef};
use super::super::{MAX_STACK_PARTS, REST, TrailFiles};
use super::{Between, Composer, What};
use crate::atlas::{Crate, covers};

/// How wide the big picture is, in columns.
const COLUMNS: f64 = 6.0;

impl Composer<'_> {
    /// The layers are laid out with the atlas, see [`TrailFiles::plan`]. This
    /// only says what is wrong with them.
    pub(super) fn layers(&mut self, files: &TrailFiles) {
        let laid = self.the_one(files, "layers", |f| {
            Some(f.layers.as_slice()).filter(|l| !l.is_empty())
        });
        let Some((file, layers)) = laid else {
            return;
        };
        for layer in layers {
            self.find.at(file, &format!("layers/{}", layer.id));
            if !self.takes(What::Layer, "", &layer.id) {
                continue;
            }
            if layer.id == REST {
                self.problem("this id is the one of the files that no layer names");
            }
            for path in &layer.paths {
                let files = &self.find.index.atlas.files;
                if !files.iter().any(|f| covers(path, &f.path)) {
                    self.problem(format!("`{path}` names no file on the map"));
                }
            }
        }
    }

    pub(super) fn stack(&mut self, file: &str, def: &StackDef) -> Option<Stack> {
        let more = def.parts.len().saturating_sub(MAX_STACK_PARTS);
        if more > 0 {
            self.find.at(file, "stack");
            self.problem(format!(
                "a stack has at most {MAX_STACK_PARTS} parts, so the last {more} are left out"
            ));
        }
        let mut parts = Vec::new();
        for part in def.parts.iter().take(MAX_STACK_PARTS) {
            self.find.at(file, &format!("stack/{}", part.id));
            if !self.takes(What::Part, "", &part.id) {
                continue;
            }
            let paths = self.prefixes(&part.paths);
            if !paths.is_empty() {
                parts.push(part_of(part, paths));
            }
        }
        if parts.len() < 2 {
            self.find.at(file, "stack");
            self.problem("a stack needs at least two parts");
            return None;
        }
        let uses = self.uses(&parts);
        // Of a crate the page says that nothing uses it. Only a manifest can tell.
        let told = def.noun != "crate" || self.all_crates(&parts).is_some();
        let noun = if told { &def.noun } else { "part" };
        Some(Stack {
            noun: noun.to_owned(),
            parts,
            uses,
        })
    }

    /// Which part uses which: what the manifests say when each part is a crate,
    /// and else what the links between the files say. Of two that use each other,
    /// the one that uses more is the user.
    fn uses(&self, parts: &[StackPart]) -> Vec<StackUse> {
        let used: Box<dyn Fn(usize, usize) -> bool> = if let Some(crates) = self.all_crates(parts) {
            Box::new(move |a, b| crates[a].uses.contains(&crates[b].name))
        } else {
            let count = self.links(parts, &self.parts_of_files(parts));
            Box::new(move |a, b| count[a][b] > count[b][a])
        };
        let all = 0..parts.len();
        let pairs = all.clone().flat_map(|a| all.clone().map(move |b| (a, b)));
        pairs
            .filter(|&(a, b)| a != b && used(a, b))
            .map(|(a, b)| StackUse {
                from: parts[a].id.clone(),
                to: parts[b].id.clone(),
            })
            .collect()
    }

    /// The crate that each part is, when all of them are one.
    fn all_crates(&self, parts: &[StackPart]) -> Option<Vec<&Crate>> {
        let crate_of = |p: &StackPart| match p.paths.as_slice() {
            [one] => {
                let dir = one.trim_end_matches('/');
                self.crates.iter().find(|(d, _)| *d == dir).map(|(_, c)| c)
            }
            _ => None,
        };
        parts.iter().map(crate_of).collect()
    }

    /// The part that each file is in.
    fn parts_of_files(&self, parts: &[StackPart]) -> Vec<Option<usize>> {
        let files = &self.find.index.atlas.files;
        let paths = || parts.iter().map(|p| p.paths.as_slice());
        let part = files.iter().map(|f| longest_match(paths(), &f.path));
        part.collect()
    }

    /// `[a][b]`: how many links go from part `a` to part `b`.
    fn links(&self, parts: &[StackPart], part: &[Option<usize>]) -> Vec<Vec<usize>> {
        let mut count = vec![vec![0; parts.len()]; parts.len()];
        for (f, a) in part.iter().enumerate() {
            for n in self.find.index.uses(f) {
                if let (Some(a), Some(b)) = (a, part[n.file]) {
                    count[*a][b] += n.count;
                }
            }
        }
        count
    }

    /// Every question about the stack asks this, so it is worked out once.
    fn between(&self, parts: &[StackPart]) -> Option<&Between> {
        let between = self.between.get_or_init(|| {
            if self.all_crates(parts).is_some() {
                return None;
            }
            let part = self.parts_of_files(parts);
            Some(Between {
                links: self.links(parts, &part),
                naming: self.find.index.parts_naming(&part, parts.len()),
            })
        });
        between.as_ref()
    }

    /// The parts that use the part `id`, also those that it uses more and that
    /// have no arrow to it. The graph misses a link now and then, so a part whose
    /// code names a type of it is one of them.
    pub(super) fn users(&self, stack: &Stack, id: &str) -> BTreeSet<usize> {
        let parts = &stack.parts;
        let drawn = stack.uses.iter().filter(|u| u.to == id);
        let drawn = drawn.filter_map(|u| parts.iter().position(|p| p.id == u.from));
        let mut users: BTreeSet<usize> = drawn.collect();
        let to = parts.iter().position(|p| p.id == id);
        if let (Some(to), Some(between)) = (to, self.between(parts)) {
            let others = (0..parts.len()).filter(|&a| a != to);
            users.extend(others.filter(|&a| between.links[a][to] > 0 || between.naming[a][to]));
        }
        users
    }

    /// The parts that no link from another part leads to, and of which the code of
    /// no other part names a type.
    pub(super) fn unused(&self, stack: &Stack) -> BTreeSet<usize> {
        let parts = &stack.parts;
        let mut unused: BTreeSet<usize> = (0..parts.len()).collect();
        unused.retain(|&b| stack.uses.iter().all(|u| u.to != parts[b].id));
        if let Some(between) = self.between(parts) {
            let uses = |a: usize, b: usize| between.links[a][b] > 0 || between.naming[a][b];
            unused.retain(|&b| (0..parts.len()).all(|a| a == b || !uses(a, b)));
        }
        unused
    }

    pub(super) fn picture(&mut self, file: &str, def: &PictureDef) -> Option<Picture> {
        let mut boxes: Vec<PictureBox> = Vec::new();
        for b in &def.boxes {
            self.find.at(file, &format!("picture/{}", b.id));
            if self.takes(What::Box, "", &b.id) {
                boxes.extend(self.picture_box(b));
            }
        }
        self.find.at(file, "picture");
        if boxes.is_empty() {
            self.problem("a picture needs a box");
            return None;
        }
        let mut both = |from: &str, to: &str| {
            [from, to].into_iter().fold(true, |all, id| {
                let known = boxes.iter().any(|b| b.id == id);
                self.is_there(known, What::Box, "", id) && all
            })
        };
        let arrows = &def.arrows;
        let arrows: Vec<_> = arrows
            .iter()
            .filter(|a| both(&a.from, &a.to))
            .cloned()
            .collect();
        let unseen = &def.unseen;
        let unseen: Vec<_> = unseen
            .iter()
            .filter(|a| both(&a.from, &a.to))
            .cloned()
            .collect();
        let zone = def.zone.clone().filter(|z| z.from_row <= z.to_row);
        if zone.is_none() && def.zone.is_some() {
            self.problem("the frame ends above its first row");
        }
        Some(Picture {
            zone,
            boxes,
            arrows,
            unseen,
        })
    }

    fn picture_box(&mut self, def: &BoxDef) -> Option<PictureBox> {
        let (column, width) = (def.column, def.width);
        if !(column >= 0.0 && width > 0.0 && column + width <= COLUMNS) {
            self.problem(format!("the box does not fit into {COLUMNS} columns"));
            return None;
        }
        Some(PictureBox {
            id: def.id.clone(),
            row: def.row,
            column,
            width,
            title: def.title.clone(),
            summary: def.summary.clone(),
            outside: def.outside,
            paths: self.prefixes(&def.paths),
            words: def.words.clone(),
        })
    }
}

fn part_of(def: &PartDef, paths: Vec<String>) -> StackPart {
    StackPart {
        id: def.id.clone(),
        title: def.title.clone(),
        summary: def.summary.clone(),
        paths,
        words: def.words.clone(),
    }
}
