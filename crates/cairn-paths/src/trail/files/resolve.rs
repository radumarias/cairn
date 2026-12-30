//! From what a trail file calls a place to where it is in the code.

use cairn_core::trail::{Anchor, TrailProblem};
use cairn_core::{NodeKind, Span};
use serde_json::{Map, Value};

use super::MAX_PROBLEMS;
use super::parse::Place;
use crate::trail::index::Index;

/// Of several symbols with one name, the first kind here is meant: `Store` is
/// the type, not its block of methods.
const RANK: [NodeKind; 13] = [
    NodeKind::Struct,
    NodeKind::Enum,
    NodeKind::Trait,
    NodeKind::Type,
    NodeKind::Function,
    NodeKind::Method,
    NodeKind::Const,
    NodeKind::Macro,
    NodeKind::Module,
    NodeKind::Impl,
    NodeKind::Variant,
    NodeKind::Unknown,
    NodeKind::Test,
];

/// Finds places, and keeps a list of those it does not find.
pub(super) struct Resolver<'a> {
    pub index: &'a Index<'a>,
    problems: Vec<TrailProblem>,
    /// How many problems there are, listed or not.
    count: usize,
    /// The trail file that is being read.
    file: String,
    /// Where in it.
    place: String,
}

impl<'a> Resolver<'a> {
    pub fn new(index: &'a Index<'a>, problems: Vec<TrailProblem>) -> Self {
        Self {
            index,
            count: problems.len(),
            problems,
            file: String::new(),
            place: String::new(),
        }
    }

    /// Says what is being read from here on.
    pub fn at(&mut self, file: &str, place: &str) {
        file.clone_into(&mut self.file);
        place.clone_into(&mut self.place);
    }

    pub fn problem(&mut self, message: String) {
        self.count += 1;
        if self.problems.len() < MAX_PROBLEMS {
            self.problems.push(TrailProblem {
                file: self.file.clone(),
                place: self.place.clone(),
                message,
            });
        }
    }

    pub fn into_problems(mut self) -> Vec<TrailProblem> {
        let more = self.count - self.problems.len();
        if more > 0 {
            self.problems.push(TrailProblem {
                file: super::TRAIL_DIR.to_owned(),
                place: String::new(),
                message: format!("{more} more problems are not listed"),
            });
        }
        self.problems
    }

    /// Where a place is. `None`, and a problem, when it is not there or not
    /// clear.
    pub fn find(&mut self, place: &Place) -> Option<Anchor> {
        look(self.index, place)
            .map_err(|message| self.problem(message))
            .ok()
    }

    /// The places that are there.
    pub fn all(&mut self, places: &[Place]) -> Vec<Anchor> {
        places.iter().filter_map(|p| self.find(p)).collect()
    }

    /// Every one of the places, or none when one is gone.
    pub fn every(&mut self, places: &[Place]) -> Option<Vec<Anchor>> {
        let found = self.all(places);
        (found.len() == places.len()).then_some(found)
    }

    /// The number of a file on the map.
    pub fn file(&mut self, path: &str) -> Option<usize> {
        let found = self.index.find_file(path);
        if found.is_none() {
            self.problem(format!("there is no file `{path}` on the map"));
        }
        found
    }

    /// Where a question of the kind `line` looks, see [`line_in`].
    pub fn line_in(&mut self, at: &Place, before: u32, text: &str) -> Option<(Anchor, u32)> {
        line_in(self.index, at, before, text)
            .map_err(|message| self.problem(message))
            .ok()
    }

    /// `data` with every place in it found. One that is not there becomes
    /// `null`.
    pub fn within(&mut self, data: &Value) -> Value {
        match data {
            Value::Object(map) => match as_place(map) {
                Some(place) => {
                    let found = self.find(&place);
                    found.map_or(Value::Null, |a| {
                        serde_json::to_value(a).unwrap_or(Value::Null)
                    })
                }
                None => map
                    .iter()
                    .map(|(k, v)| (k.clone(), self.within(v)))
                    .collect::<Map<_, _>>()
                    .into(),
            },
            Value::Array(items) => items.iter().map(|v| self.within(v)).collect(),
            other => other.clone(),
        }
    }
}

/// Where a place is, or why it is not there.
pub(super) fn look(index: &Index<'_>, place: &Place) -> Result<Anchor, String> {
    let file = index
        .find_file(&place.f)
        .ok_or_else(|| format!("there is no file `{}` on the map", place.f))?;
    let symbol = match &place.s {
        Some(name) => Some(symbol(index, file, name)?),
        None => None,
    };
    let mut span = symbol.map(|s| index.symbol(s).span);
    if let Some(text) = &place.m {
        span = Some(line(index, file, span, text)?);
    }
    Ok(Anchor {
        file: place.f.clone(),
        span,
        node: symbol.map(|s| index.symbol(s).id.clone()),
        note: place.n.clone(),
        confidence: None,
        score: None,
    })
}

/// The lines a question of the kind `line` looks in: the whole of `at` with its
/// comment and attributes and `before` lines more, and the right line in them.
pub(super) fn line_in(
    index: &Index<'_>,
    at: &Place,
    before: u32,
    text: &str,
) -> Result<(Anchor, u32), String> {
    let mut found = look(index, at)?;
    let file = index
        .find_file(&at.f)
        .ok_or_else(|| format!("there is no file `{}` on the map", at.f))?;
    let span = found.span.unwrap_or(Span {
        start: 1,
        end: index.file(file).lines,
    });
    let start = index.widened(file, span.start);
    let span = Span {
        start: start.saturating_sub(before).max(1),
        end: span.end,
    };
    found.span = Some(span);
    found.note = None;
    let line = line(index, file, Some(span), text)?;
    Ok((found, line.start))
}

/// An object with `f` and nothing but what a place has is a place.
fn as_place(map: &Map<String, Value>) -> Option<Place> {
    map.contains_key("f")
        .then(|| serde_json::from_value(Value::Object(map.clone())).ok())
        .flatten()
}

fn symbol(index: &Index<'_>, file: usize, name: &str) -> Result<usize, String> {
    let (owner, bare) = match name.rsplit_once("::").or_else(|| name.rsplit_once('.')) {
        Some((owner, bare)) => (Some(owner), bare),
        None => (None, name),
    };
    let mut found: Vec<usize> = index
        .symbols_of(file)
        .filter(|&s| {
            let symbol = index.symbol(s);
            symbol.name == bare && owner.is_none_or(|o| symbol.owner.as_deref() == Some(o))
        })
        .collect();
    let path = &index.file(file).path;
    let rank = |s: usize| RANK.iter().position(|k| *k == index.symbol(s).kind);
    if let Some(best) = found.iter().map(|&s| rank(s)).min() {
        found.retain(|&s| rank(s) == best);
    }
    match found.as_slice() {
        [] => Err(format!("`{path}` has no symbol `{name}`")),
        [one] => Ok(*one),
        several => {
            let lines: Vec<String> = several
                .iter()
                .map(|&s| index.symbol(s).span.start.to_string())
                .collect();
            Err(format!(
                "`{path}` has more than one `{name}`, on the lines {}",
                lines.join(", ")
            ))
        }
    }
}

/// The one line that holds `text`, inside `span` when it is given.
fn line(index: &Index<'_>, file: usize, span: Option<Span>, text: &str) -> Result<Span, String> {
    let lines = index.lines_with(file, span, text);
    let path = &index.file(file).path;
    match lines.as_slice() {
        [] => Err(format!("no line of `{path}` holds `{text}`")),
        [one] => Ok(Span {
            start: *one,
            end: *one,
        }),
        several => Err(format!("{} lines of `{path}` hold `{text}`", several.len())),
    }
}
