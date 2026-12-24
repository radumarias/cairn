//! The drawings of the whole codebase: the layers of the map, the stack and the
//! big picture.

use std::cmp::Reverse;

use cairn_core::trail::{Picture, PictureBox, Stack, StackPart, StackUse};

use super::super::parse::{BoxDef, PartDef, PictureDef, StackDef};
use super::super::{MAX_STACK_PARTS, REST, TrailFiles};
use super::{Composer, What};
use crate::atlas::covers;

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
        Some(Stack {
            noun: def.noun.clone(),
            parts,
            uses,
        })
    }

    /// Which part uses which: what the manifests say when each part is a crate,
    /// and else what the links between the files say.
    fn uses(&self, parts: &[StackPart]) -> Vec<StackUse> {
        let crate_of = |p: &StackPart| match p.paths.as_slice() {
            [one] => {
                let dir = one.trim_end_matches('/');
                self.crates.iter().find(|(d, _)| *d == dir).map(|(_, c)| c)
            }
            _ => None,
        };
        let crates: Option<Vec<_>> = parts.iter().map(crate_of).collect();
        let used: Box<dyn Fn(usize, usize) -> bool> = if let Some(crates) = crates {
            Box::new(move |a, b| crates[a].uses.contains(&crates[b].name))
        } else {
            let index = self.find.index;
            let files = &index.atlas.files;
            let paths = || parts.iter().map(|p| p.paths.as_slice());
            let part = files.iter().map(|f| nearest(paths(), &f.path));
            let part: Vec<Option<usize>> = part.collect();
            let mut count = vec![vec![0; parts.len()]; parts.len()];
            for (f, a) in part.iter().enumerate() {
                for n in index.uses(f) {
                    if let (Some(a), Some(b)) = (a, part[n.file]) {
                        count[*a][b] += n.count;
                    }
                }
            }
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

/// Which of several lists of beginnings of paths names most of `file`, such as
/// the parts of the stack or the boxes of the picture. The first one of equals.
pub fn nearest<'a>(lists: impl Iterator<Item = &'a [String]>, file: &str) -> Option<usize> {
    let longest = |paths: &[String]| {
        let names = paths.iter().filter(|p| file.starts_with(p.as_str()));
        names.map(|p| p.len() + 1).max()
    };
    lists
        .map(longest)
        .enumerate()
        .filter_map(|(i, len)| Some((len?, Reverse(i))))
        .max()
        .map(|(_, Reverse(i))| i)
}
