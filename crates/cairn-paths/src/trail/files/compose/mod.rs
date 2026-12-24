//! Puts the trail files together: every place found, every name checked, and
//! what cannot be used left out.

mod flows;
mod lessons;
mod questions;
mod whole;

use std::cell::OnceCell;
use std::collections::HashSet;

use cairn_core::trail::{Stack, Trail, TrailAuthor, TrailRoute};

use super::parse::{File, RouteDef};
use super::resolve::Resolver;
use super::{TrailFiles, is_id};
use crate::atlas::Crates;
use crate::trail::index::Index;

/// The trail that `files` hold. `stack` is the one a chapter draws when the
/// files bring none.
pub(in crate::trail) fn compose(
    index: &Index<'_>,
    crates: &Crates,
    files: &TrailFiles,
    stack: Option<Stack>,
) -> Trail {
    let mut c = Composer {
        find: Resolver::new(index, files.problems.clone()),
        crates,
        written: HashSet::new(),
        between: OnceCell::new(),
        trail: Trail {
            author: TrailAuthor::Written,
            blurb: String::new(),
            chapters: Vec::new(),
            flows: Vec::new(),
            purposes: Vec::new(),
            routes: Vec::new(),
            starters: Vec::new(),
            picture: None,
            stack,
            problems: Vec::new(),
        },
    };
    c.layers(files);
    if let Some((_, blurb)) = c.the_one(files, "blurb", |f| f.blurb.as_ref()) {
        c.trail.blurb.clone_from(blurb);
    }
    if let Some((file, def)) = c.the_one(files, "stack", |f| f.stack.as_ref()) {
        let stack = c.stack(file, def);
        c.trail.stack = stack.or(c.trail.stack.take());
    }
    if let Some((file, def)) = c.the_one(files, "picture", |f| f.picture.as_ref()) {
        c.trail.picture = c.picture(file, def);
    }
    for (file, f) in &files.files {
        for def in &f.purposes {
            let made = c.purpose(file, def);
            c.trail.purposes.extend(made);
        }
    }
    for (file, f) in &files.files {
        for def in &f.flows {
            let made = c.flow(file, def);
            c.trail.flows.extend(made);
        }
    }
    for (file, f) in &files.files {
        for def in &f.chapters {
            let made = c.chapter(file, def);
            c.trail.chapters.extend(made);
        }
    }
    for (file, f) in &files.files {
        for def in &f.routes {
            let made = c.route(file, def);
            c.trail.routes.extend(made);
        }
        for def in &f.starters {
            c.find.at(file, "starters");
            if c.has_stop(&def.stop) {
                c.trail.starters.push(def.clone());
            }
        }
    }
    c.trail.problems = c.find.into_problems();
    c.trail
}

/// The kinds of things that have an id, each with its own names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum What {
    Layer,
    Part,
    Box,
    Purpose,
    Flow,
    Actor,
    Step,
    Way,
    Chapter,
    Stop,
    Route,
}

impl What {
    fn name(self) -> &'static str {
        match self {
            Self::Layer => "layer",
            Self::Part => "part",
            Self::Box => "box",
            Self::Purpose => "purpose",
            Self::Flow => "flow",
            Self::Actor => "actor",
            Self::Step => "step",
            Self::Way => "way",
            Self::Chapter => "chapter",
            Self::Stop => "stop",
            Self::Route => "route",
        }
    }
}

struct Composer<'a> {
    find: Resolver<'a>,
    crates: &'a Crates,
    /// Every id the files give, used or not: its kind, the flow it belongs to
    /// and the id.
    written: HashSet<(What, String, String)>,
    /// What the files of one part of the stack have to do with those of another.
    /// `None` when the parts are crates: their manifests say it all.
    between: OnceCell<Option<Between>>,
    trail: Trail,
}

/// `[a][b]` for the parts `a` and `b` of the stack.
struct Between {
    /// How many links go from `a` to `b`.
    links: Vec<Vec<usize>>,
    /// Whether the code of `a` names a type of `b`.
    naming: Vec<Vec<bool>>,
}

impl Composer<'_> {
    fn problem(&mut self, message: impl Into<String>) {
        self.find.problem(message.into());
    }

    /// Whether `id` can stand for a new thing.
    fn takes(&mut self, what: What, within: &str, id: &str) -> bool {
        let name = what.name();
        if !is_id(id) {
            self.problem(format!(
                "`{id}` cannot be the id of a {name}: an id is letters, digits, `-`, `_` and `.`, \
                 and does not begin with `g-`"
            ));
            return false;
        }
        let new = self
            .written
            .insert((what, within.to_owned(), id.to_owned()));
        if !new {
            self.problem(format!("there is another {name} `{id}` before this one"));
        }
        new
    }

    /// `known`, and a problem when nobody wrote `id`. What was written and left
    /// out has its problem already.
    fn is_there(&mut self, known: bool, what: What, within: &str, id: &str) -> bool {
        let key = (what, within.to_owned(), id.to_owned());
        if !known && !self.written.contains(&key) {
            self.problem(format!("there is no {} `{id}`", what.name()));
        }
        known
    }

    fn has_stop(&mut self, id: &str) -> bool {
        let known = self
            .trail
            .chapters
            .iter()
            .flat_map(|c| &c.stops)
            .any(|s| s.id == id);
        self.is_there(known, What::Stop, "", id)
    }

    /// What only one file can give: the first one that does.
    fn the_one<'f, T: ?Sized>(
        &mut self,
        files: &'f TrailFiles,
        key: &str,
        get: impl Fn(&'f File) -> Option<&'f T>,
    ) -> Option<(&'f str, &'f T)> {
        let mut found: Option<(&str, &T)> = None;
        for (file, f) in &files.files {
            let Some(value) = get(f) else { continue };
            if let Some((first, _)) = found {
                self.find.at(file, key);
                self.problem(format!("`{first}` gives the `{key}` already"));
            } else {
                found = Some((file, value));
            }
        }
        found
    }

    /// The beginnings of paths that name something.
    fn prefixes(&mut self, paths: &[String]) -> Vec<String> {
        let files = &self.find.index.atlas.files;
        let mut out = Vec::new();
        for path in paths {
            if files.iter().any(|f| f.path.starts_with(path.as_str())) {
                out.push(path.clone());
            } else {
                self.problem(format!("no file on the map begins with `{path}`"));
            }
        }
        out
    }

    fn route(&mut self, file: &str, def: &RouteDef) -> Option<TrailRoute> {
        self.find.at(file, &def.id);
        if !self.takes(What::Route, "", &def.id) {
            return None;
        }
        let stops = match &def.stops {
            None => None,
            Some(ids) => {
                let mut stops = Vec::new();
                for id in ids {
                    // On a second visit nobody could tell where the reader is.
                    if stops.contains(id) {
                        self.problem(format!("the route has the stop `{id}` twice"));
                    } else if self.has_stop(id) {
                        stops.push(id.clone());
                    }
                }
                if stops.is_empty() {
                    self.problem("a route needs a stop");
                    return None;
                }
                Some(stops)
            }
        };
        Some(TrailRoute {
            id: def.id.clone(),
            title: def.title.clone(),
            summary: def.summary.clone(),
            stops,
        })
    }
}
