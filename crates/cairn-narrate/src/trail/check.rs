//! Checks an answer against the code. What does not hold is left out, and said,
//! so that the agent can put it right once.

use std::collections::HashSet;

use cairn_core::trail::Anchor;

use super::answer::{
    ArrowText, AskText, ExplainText, FlowText, IdeaText, Kind, Lesson, Outline, Place,
    QuestionText, SheetText, StopShape, StopText, TrapText,
};
use super::file::chapter_id;
use super::ground::Ground;
use super::{Material, Subject, Task, slug};
use crate::narration::cite::clean_text;

/// The most characters of a title, of a sentence beside a drawing, and of a
/// paragraph.
const TITLE: usize = 70;
const LINE: usize = 160;
const PARAGRAPH: usize = 900;

/// The most paragraphs, points and options.
const PARAGRAPHS: usize = 4;
const POINTS: usize = 6;
const OPTIONS: usize = 6;

/// The fewest stops that make a chapter, and steps that make a flow.
const LEAST_STOPS: usize = 2;
const LEAST_STEPS: usize = 3;

/// What is left of an answer.
#[derive(Debug)]
pub(super) struct Checked<A> {
    /// What holds. `None` when too little does.
    pub kept: Option<A>,
    /// What does not, each with the reason.
    pub faults: Vec<String>,
    /// How much is left, to compare two answers.
    pub worth: usize,
}

/// Checks one answer.
pub(super) struct Check<'a> {
    material: &'a Material<'a>,
    ground: &'a Ground<'a>,
    /// What the codebase is made of. Empty while that is what is checked.
    outline: &'a Outline,
    /// Which part of the stack uses which.
    uses: &'a [(String, String)],
    /// Where in the answer it is.
    at: String,
    faults: Vec<String>,
}

impl<'a> Check<'a> {
    pub fn new(
        material: &'a Material<'a>,
        ground: &'a Ground<'a>,
        outline: &'a Outline,
        uses: &'a [(String, String)],
    ) -> Self {
        Self {
            material,
            ground,
            outline,
            uses,
            at: String::new(),
            faults: Vec::new(),
        }
    }

    fn fault(&mut self, what: impl std::fmt::Display) {
        self.faults.push(format!("{}: {what}", self.at));
    }

    // ---- texts

    /// `text` on one line and not longer than `max` characters.
    fn text(&mut self, name: &str, text: &str, max: usize) -> String {
        let text = clean_text(text);
        let long = text.chars().count();
        if long <= max {
            return text;
        }
        self.fault(format!(
            "`{name}` has {long} characters, and {max} is the most"
        ));
        shorten(&text, max)
    }

    fn texts(&mut self, name: &str, texts: &[String], count: usize, max: usize) -> Vec<String> {
        let texts = texts.iter().filter(|t| !t.trim().is_empty()).take(count);
        texts.map(|t| self.text(name, t, max)).collect()
    }

    /// Whether every text that must be there is.
    fn has(&mut self, texts: &[(&str, bool)]) -> bool {
        let missing: Vec<&str> = texts
            .iter()
            .filter(|(_, ok)| !ok)
            .map(|(n, _)| *n)
            .collect();
        if !missing.is_empty() {
            self.fault(format!("`{}` is empty", missing.join("`, `")));
        }
        missing.is_empty()
    }

    // ---- places

    /// `place` as it is written, and where it is. `None`, and a fault, when it
    /// is not there.
    fn place(&mut self, name: &str, place: &Place) -> Option<(Place, Anchor)> {
        let tidy = tidy_place(place);
        if tidy.f.is_empty() {
            self.fault(format!("`{name}` names no file"));
            return None;
        }
        let code = self.material.code;
        let found = code.find(&tidy).or_else(|why| {
            // The line alone is enough when the symbol beside it is wrong.
            let line = Place {
                s: String::new(),
                ..tidy.clone()
            };
            if tidy.s.is_empty() || tidy.m.is_empty() {
                return Err(why);
            }
            code.find(&line).map_err(|_| why)
        });
        match found {
            Ok(at) => {
                let s = if at.node.is_some() {
                    tidy.s
                } else {
                    String::new()
                };
                Some((Place { s, ..tidy }, at))
            }
            Err(why) => {
                let hint = self.hint(&tidy);
                self.fault(format!("`{name}`: {why}{hint}"));
                None
            }
        }
    }

    /// The places that are there.
    fn places(&mut self, name: &str, places: &[Place], max: usize) -> Vec<Place> {
        let places = places.iter().take(max);
        places
            .filter_map(|p| self.place(name, p).map(|(p, _)| p))
            .collect()
    }

    /// Every one of the places, or `None`.
    fn every(&mut self, name: &str, places: &[Place]) -> Option<Vec<Place>> {
        let found = self.places(name, places, super::MAX_PROOF);
        (found.len() == places.len().min(super::MAX_PROOF)).then_some(found)
    }

    /// What may have been meant.
    fn hint(&self, place: &Place) -> String {
        let ground = self.ground;
        let Some(file) = ground.find_file(&place.f) else {
            let like = ground.like(&place.f);
            return if like.is_empty() {
                String::new()
            } else {
                format!("; there is `{}`", like.join("`, `"))
            };
        };
        let symbol = Place {
            m: String::new(),
            ..place.clone()
        };
        if !place.s.is_empty() && self.material.code.find(&symbol).is_err() {
            let names = ground.symbols_of(file).into_iter().take(12);
            let names: Vec<String> = names.map(|s| ground.name(s)).collect();
            return format!("; it has `{}`", names.join("`, `"));
        }
        "; copy a piece of one line exactly as a CODE block has it, long enough to be in no other \
         line"
            .to_owned()
    }

    /// The beginnings of paths that name something.
    fn paths(&mut self, paths: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        for path in paths {
            let path = tidy_path(path);
            if path.is_empty() || out.contains(&path) {
                continue;
            }
            if self.ground.begins(&path) {
                out.push(path);
            } else {
                self.fault(format!("no file begins with `{path}`"));
            }
        }
        out
    }

    // ---- the outline

    pub fn outline(mut self, mut o: Outline) -> Checked<Outline> {
        "the answer".clone_into(&mut self.at);
        o.blurb = self.text("blurb", &o.blurb, LINE);
        o.noun = self.text("noun", &o.noun, 20);
        if o.noun.is_empty() {
            "part".clone_into(&mut o.noun);
        }

        let mut ids = HashSet::new();
        o.boxes.truncate(super::MAX_BOXES);
        o.boxes.retain_mut(|b| {
            self.at = format!("boxes, `{}`", b.id);
            b.id = slug(&b.id);
            b.title = self.text("title", &b.title, 40);
            b.summary = self.text("summary", &b.summary, 90);
            b.words = self.texts("words", &b.words, POINTS, 40);
            b.paths = self.paths(&b.paths);
            b.key = self.places("key", &b.key, super::MAX_KEYS);
            if !b.outside && b.paths.is_empty() {
                self.fault("a box of the program needs `paths` that name its files");
                return false;
            }
            self.has(&[("title", !b.title.is_empty())]) && self.is_new(&mut ids, &b.id)
        });
        // The rows without gaps.
        let mut rows: Vec<u32> = o.boxes.iter().map(|b| b.row).collect();
        rows.sort_unstable();
        rows.dedup();
        for b in &mut o.boxes {
            let row = rows.iter().position(|r| *r == b.row).unwrap_or(0);
            b.row = u32::try_from(row).unwrap_or(0);
        }
        let links = std::mem::take(&mut o.links);
        o.links = self.arrows(&o, links);

        let mut ids = HashSet::new();
        o.parts.truncate(super::MAX_PARTS);
        o.parts.retain_mut(|p| {
            self.at = format!("parts, `{}`", p.id);
            p.id = slug(&p.id);
            p.title = self.text("title", &p.title, 40);
            p.summary = self.text("summary", &p.summary, 90);
            p.words = self.texts("words", &p.words, POINTS, 40);
            p.paths = self.paths(&p.paths);
            p.key = self.places("key", &p.key, super::MAX_KEYS);
            let whole = [
                ("title", !p.title.is_empty()),
                ("paths", !p.paths.is_empty()),
            ];
            self.has(&whole) && self.is_new(&mut ids, &p.id)
        });

        let mut ids = HashSet::new();
        o.purposes.truncate(super::MAX_PURPOSES);
        o.purposes.retain_mut(|p| {
            self.at = format!("purposes, `{}`", p.id);
            p.id = slug(&p.id);
            p.title = self.text("title", &p.title, TITLE);
            p.summary = self.text("summary", &p.summary, LINE);
            p.rule = self.text("rule", &p.rule, LINE);
            p.code = self.places("code", &p.code, super::MAX_KEYS);
            let whole = [
                ("title", !p.title.is_empty()),
                ("summary", !p.summary.is_empty()),
                ("rule", !p.rule.is_empty()),
                ("code", !p.code.is_empty()),
            ];
            self.has(&whole) && self.is_new(&mut ids, &p.id)
        });

        // The other chapters have these.
        let mut ids: HashSet<String> = [
            Task::Picture,
            Task::Stack,
            Task::Ideas,
            Task::Find,
            Task::Change,
        ]
        .map(|t| chapter_id(t).to_owned())
        .into();
        o.flows.truncate(super::MAX_FLOWS);
        o.flows.retain_mut(|f| {
            self.at = format!("flows, `{}`", f.id);
            f.id = slug(&f.id);
            f.title = self.text("title", &f.title, TITLE);
            f.ask = self.text("ask", &f.ask, LINE);
            f.key = self.places("key", &f.key, super::MAX_KEYS);
            let whole = [("title", !f.title.is_empty()), ("key", !f.key.is_empty())];
            self.has(&whole) && self.is_new(&mut ids, &f.id)
        });

        o.ideas.truncate(super::MAX_IDEAS);
        o.ideas.retain_mut(|i| {
            self.at = format!("ideas, \"{}\"", clean_text(&i.title));
            self.subject(i)
        });
        "change".clone_into(&mut self.at);
        if !self.subject(&mut o.change) {
            o.change = Subject::default();
        }

        let worth = o.boxes.len() + o.links.len() + o.parts.len() + 3 * o.flows.len();
        let worth = worth + o.purposes.len() + 2 * o.ideas.len() + 2 * o.change.key.len().min(1);
        let enough = o.boxes.len() >= 2 || !o.flows.is_empty() || o.ideas.len() >= LEAST_STOPS;
        Checked {
            kept: enough.then_some(o),
            faults: self.faults,
            worth,
        }
    }

    fn subject(&mut self, s: &mut Subject) -> bool {
        s.title = self.text("title", &s.title, TITLE);
        s.about = self.text("about", &s.about, 400);
        s.key = self.places("key", &s.key, super::MAX_KEYS);
        self.has(&[("title", !s.title.is_empty()), ("key", !s.key.is_empty())])
    }

    fn is_new(&mut self, ids: &mut HashSet<String>, id: &str) -> bool {
        if id.is_empty() {
            self.fault("the `id` needs a letter or a digit");
            return false;
        }
        let new = ids.insert(id.to_owned());
        if !new {
            self.fault(format!("there is another `{id}` before this one"));
        }
        new
    }

    /// The arrows of the big picture that the code bears out, and those that
    /// come with a reason why it cannot.
    fn arrows(&mut self, o: &Outline, arrows: Vec<ArrowText>) -> Vec<ArrowText> {
        let paths: Vec<&[String]> = o.boxes.iter().map(|b| b.paths.as_slice()).collect();
        let linked = self.ground.linked(&paths);
        let mut out: Vec<ArrowText> = Vec::new();
        for arrow in arrows.into_iter().take(super::MAX_ARROWS) {
            let (from, to) = (slug(&arrow.from), slug(&arrow.to));
            self.at = format!("links, from `{from}` to `{to}`");
            let find = |id: &str| o.boxes.iter().position(|b| b.id == id);
            let (Some(a), Some(b)) = (find(&from), find(&to)) else {
                self.fault("there is no such box");
                continue;
            };
            if a == b || out.iter().any(|o| o.from == from && o.to == to) {
                continue;
            }
            let mut why = self.text("why", &arrow.why, 90);
            if linked.contains(&(a, b)) {
                why.clear();
            } else if why.is_empty() {
                let back = if linked.contains(&(b, a)) {
                    "; there is one the other way round"
                } else {
                    ""
                };
                self.fault(format!(
                    "no link of the code goes this way{back}. Leave the arrow out, or say in \
                     `why` what goes there that the code cannot show"
                ));
                continue;
            }
            out.push(ArrowText { from, to, why });
        }
        out
    }

    // ---- a chapter

    pub fn lesson(mut self, mut l: Lesson, shape: &StopShape) -> Checked<Lesson> {
        "the chapter".clone_into(&mut self.at);
        l.goal = self.text("goal", &l.goal, LINE);
        l.can = self.texts("can", &l.can, PARAGRAPHS, 120);
        l.explain = self.explain(&l.explain);
        l.sheet = self.sheet(&l.sheet);
        let stops = std::mem::take(&mut l.stops);
        for (i, stop) in stops.into_iter().take(shape.max).enumerate() {
            self.at = format!("stop {}, \"{}\"", i + 1, clean_text(&stop.title));
            l.stops.extend(self.stop(stop, shape));
        }
        let questions = l.stops.iter().filter(|s| !s.question.is_empty()).count();
        let worth = 3 * l.stops.len() + 2 * questions;
        if l.stops.len() < LEAST_STOPS {
            "the chapter".clone_into(&mut self.at);
            self.fault(format!("it needs {LEAST_STOPS} stops that hold"));
        }
        Checked {
            kept: (l.stops.len() >= LEAST_STOPS).then_some(l),
            faults: self.faults,
            worth,
        }
    }

    fn explain(&mut self, e: &ExplainText) -> ExplainText {
        let out = ExplainText {
            ask: self.text("ask", &e.ask, LINE),
            model: self.text("model", &e.model, PARAGRAPH),
            points: self.texts("points", &e.points, POINTS, 120),
        };
        if out.ask.is_empty() || out.model.is_empty() || out.points.is_empty() {
            return ExplainText::default();
        }
        out
    }

    fn sheet(&mut self, s: &SheetText) -> SheetText {
        let out = SheetText {
            question: self.text("question", &s.question, LINE),
            answer: self.text("answer", &s.answer, PARAGRAPH),
            left_out: self.texts("left_out", &s.left_out, POINTS, 200),
        };
        if out.question.is_empty() || out.answer.is_empty() {
            return SheetText::default();
        }
        out
    }

    fn stop(&mut self, s: StopText, shape: &StopShape) -> Option<StopText> {
        let title = self.text("title", &s.title, TITLE);
        let found: Vec<Option<Place>> =
            s.at.iter()
                .take(super::MAX_PLACES)
                .map(|p| self.place("at", p).map(|(p, _)| p))
                .collect();
        let pins = Pins::of(&found);
        let body = self.texts("body", &s.body, PARAGRAPHS, PARAGRAPH);
        let deep = self.texts("deep", &s.deep, PARAGRAPHS, PARAGRAPH);
        let comparison = self.text("comparison", &s.comparison, 200);
        let mut astray = Vec::new();
        let mut pin = |texts: Vec<String>| -> Vec<String> {
            texts.iter().map(|t| pins.text(t, &mut astray)).collect()
        };
        let (body, deep) = (pin(body), pin(deep));
        let comparison = pin(vec![comparison]).remove(0);
        for n in astray {
            self.fault(format!("`{{{n}}}` is in a text, and `at` has no place {n}"));
        }
        let at: Vec<Place> = found.into_iter().flatten().collect();
        if !self.has(&[("title", !title.is_empty()), ("body", !body.is_empty())]) {
            return None;
        }
        if shape.rich && at.is_empty() {
            self.fault("a stop needs a place in the code");
            return None;
        }
        let boxes = self.boxes(&s.boxes);
        let part = self.part(&s.part);
        let question = s
            .question
            .iter()
            .take(1)
            .filter_map(|q| self.question(q, shape.kinds))
            .collect::<Vec<_>>();
        if !shape.rich && question.is_empty() {
            return None;
        }
        Some(StopText {
            title,
            body,
            deep,
            comparison,
            at,
            boxes,
            part,
            readers_ask: self.asks(&s.readers_ask),
            idea: self.idea(&s.idea),
            trap: self.trap(&s.trap),
            question,
        })
    }

    fn boxes(&mut self, ids: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        for id in ids {
            let id = if id.trim() == "*" {
                "*".to_owned()
            } else {
                slug(id)
            };
            if id != "*" && !self.outline.boxes.iter().any(|b| b.id == id) {
                self.fault(format!("there is no box `{id}`"));
            } else if !out.contains(&id) {
                out.push(id);
            }
        }
        out
    }

    fn part(&mut self, id: &str) -> String {
        let id = slug(id);
        if !id.is_empty() && !self.outline.parts.iter().any(|p| p.id == id) {
            self.fault(format!("there is no part `{id}`"));
            return String::new();
        }
        id
    }

    /// An answer rests on its places, so it goes when one of them does.
    fn asks(&mut self, asks: &[AskText]) -> Vec<AskText> {
        let mut out = Vec::new();
        for ask in asks.iter().take(2) {
            let question = self.text("question", &ask.question, LINE);
            let answer = self.text("answer", &ask.answer, PARAGRAPH);
            let Some(proof) = self.every("proof", &ask.proof) else {
                continue;
            };
            if !question.is_empty() && !answer.is_empty() {
                out.push(AskText {
                    question,
                    answer,
                    proof,
                });
            }
        }
        out
    }

    fn idea(&mut self, ideas: &[IdeaText]) -> Vec<IdeaText> {
        let Some(idea) = ideas.first() else {
            return Vec::new();
        };
        let out = IdeaText {
            language: self.text("language", &idea.language, 30),
            title: self.text("title", &idea.title, TITLE),
            text: self.text("text", &idea.text, PARAGRAPH),
            at: if tidy_place(&idea.at).f.is_empty() {
                Place::default()
            } else {
                self.place("at", &idea.at)
                    .map(|(p, _)| p)
                    .unwrap_or_default()
            },
        };
        let whole = !out.language.is_empty() && !out.title.is_empty() && !out.text.is_empty();
        whole.then_some(out).into_iter().collect()
    }

    fn trap(&mut self, traps: &[TrapText]) -> Vec<TrapText> {
        let Some(trap) = traps.first() else {
            return Vec::new();
        };
        let said = self.text("said", &trap.said, 200);
        let right = self.text("right", &trap.right, 400);
        if said.is_empty() || right.is_empty() {
            return Vec::new();
        }
        let at = self.place("at", &trap.at);
        at.map(|(at, _)| TrapText { said, right, at })
            .into_iter()
            .collect()
    }

    // ---- questions

    /// A question whose answer the code bears out, as far as it can be asked.
    fn question(&mut self, q: &QuestionText, kinds: &[Kind]) -> Option<QuestionText> {
        let place = std::mem::take(&mut self.at);
        self.at = format!("{place}, its question");
        let kept = self.question_in(q, kinds);
        self.at = place;
        kept
    }

    fn question_in(&mut self, q: &QuestionText, kinds: &[Kind]) -> Option<QuestionText> {
        let mut out = QuestionText {
            answered_by: q.answered_by,
            ask: self.text("ask", &q.ask, 240),
            hint: self.text("hint", &q.hint, 200),
            why: self.text("why", &q.why, 400),
            ..QuestionText::default()
        };
        if !self.has(&[("ask", !out.ask.is_empty()), ("why", !out.why.is_empty())]) {
            return None;
        }
        if !kinds.contains(&q.answered_by) {
            self.fault("it cannot be answered this way in this chapter");
            return None;
        }
        out.proof = self.every("proof", &q.proof)?;
        match q.answered_by {
            Kind::Choose => {
                out.right = self.texts("right", &q.right, OPTIONS, 200);
                out.wrong = self.texts("wrong", &q.wrong, OPTIONS, 200);
                let all: HashSet<&String> = out.right.iter().chain(&out.wrong).collect();
                let count = out.right.len() + out.wrong.len();
                if out.right.is_empty() || out.wrong.is_empty() {
                    self.fault("it needs a `right` answer and a `wrong` one");
                    return None;
                }
                if all.len() < count || count > OPTIONS {
                    self.fault(format!("it needs different answers, {OPTIONS} at most"));
                    return None;
                }
            }
            Kind::Order => {
                out.order = self.texts("order", &q.order, OPTIONS, 200);
                let all: HashSet<&String> = out.order.iter().collect();
                if all.len() < 3 || all.len() < out.order.len() {
                    self.fault("`order` needs at least three different entries");
                    return None;
                }
            }
            Kind::Line => {
                let at = Place {
                    m: String::new(),
                    n: String::new(),
                    ..tidy_place(&q.at)
                };
                let line = tidy_line(&q.line);
                if at.f.is_empty() || line.is_empty() {
                    self.fault("it needs the code to look in as `at`, and the right `line`");
                    return None;
                }
                if let Err(why) = self.material.code.find_line(&at, &line) {
                    let place = Place { m: line, ..at };
                    let hint = self.hint(&place);
                    self.fault(format!("{why}{hint}"));
                    return None;
                }
                (out.at, out.line) = (at, line);
                return Some(out);
            }
            Kind::File => {
                for file in q.files.iter().take(OPTIONS) {
                    let place = Place {
                        f: file.clone(),
                        ..Place::default()
                    };
                    out.files.push(self.place("files", &place)?.0.f);
                }
                if out.files.is_empty() {
                    self.fault("it needs the right file in `files`");
                    return None;
                }
                if !out.proof.is_empty() && !out.proof.iter().any(|p| out.files.contains(&p.f)) {
                    self.fault("its `proof` is in none of the right files");
                    return None;
                }
            }
            Kind::Part => {
                out.using = self.part(&q.using);
                if out.using.is_empty() && !q.using.trim().is_empty() {
                    return None;
                }
                let parts = &self.outline.parts;
                let right = |id: &str| {
                    if out.using.is_empty() {
                        !self.uses.iter().any(|(_, to)| to == id)
                    } else {
                        let mut uses = self.uses.iter();
                        uses.any(|(from, to)| from == id && *to == out.using)
                    }
                };
                let count = parts.iter().filter(|p| right(&p.id)).count();
                if count == 0 || count == parts.len() {
                    self.fault(format!(
                        "{} is right: see USES",
                        if count == 0 { "no part" } else { "every part" }
                    ));
                    return None;
                }
                return Some(out);
            }
        }
        if out.proof.is_empty() {
            self.fault("it needs a place in the code as `proof`");
            return None;
        }
        Some(out)
    }

    // ---- a flow

    pub fn flow(mut self, mut f: FlowText) -> Checked<FlowText> {
        "the flow".clone_into(&mut self.at);
        f.goal = self.text("goal", &f.goal, LINE);
        f.can = self.texts("can", &f.can, PARAGRAPHS, 120);
        f.explain = self.explain(&f.explain);
        f.sheet = self.sheet(&f.sheet);

        let mut actors = HashSet::new();
        f.actors.truncate(super::MAX_ACTORS);
        f.actors.retain_mut(|a| {
            self.at = format!("actors, `{}`", a.id);
            a.id = slug(&a.id);
            a.title = self.text("title", &a.title, 30);
            a.words = self.texts("words", &a.words, POINTS, 40);
            self.has(&[("title", !a.title.is_empty())]) && self.is_new(&mut actors, &a.id)
        });

        let mut steps = HashSet::new();
        f.steps.truncate(super::MAX_STEPS);
        f.steps.retain_mut(|s| {
            self.at = format!("steps, `{}`", s.id);
            s.id = slug(&s.id);
            (s.from, s.to) = (slug(&s.from), slug(&s.to));
            for id in [&s.from, &s.to] {
                if !actors.contains(id) {
                    self.fault(format!("there is no actor `{id}`"));
                    return false;
                }
            }
            s.message = self.text("message", &s.message, 60);
            s.title = self.text("title", &s.title, TITLE);
            let body = self.texts("body", &s.body, PARAGRAPHS, PARAGRAPH);
            let deep = self.texts("deep", &s.deep, PARAGRAPHS, PARAGRAPH);
            let Some((at, _)) = self.place("at", &s.at) else {
                return false;
            };
            s.at = at;
            let pins = Pins::of(&[Some(())]);
            let mut astray = Vec::new();
            s.body = body.iter().map(|t| pins.text(t, &mut astray)).collect();
            s.deep = deep.iter().map(|t| pins.text(t, &mut astray)).collect();
            for n in astray {
                self.fault(format!(
                    "`{{{n}}}` is in a text, and a step has one place, {{1}}"
                ));
            }
            s.purpose = slug(&s.purpose);
            if !s.purpose.is_empty() && !self.outline.purposes.iter().any(|p| p.id == s.purpose) {
                self.fault(format!("there is no purpose `{}`", s.purpose));
                s.purpose.clear();
            }
            let question = s.question.first().cloned();
            s.question = question
                .and_then(|q| self.question(&q, super::FLOW_KINDS))
                .into_iter()
                .collect();
            let whole = [
                ("message", !s.message.is_empty()),
                ("title", !s.title.is_empty()),
                ("body", !s.body.is_empty()),
            ];
            self.has(&whole) && self.is_new(&mut steps, &s.id)
        });

        let mut ids = HashSet::new();
        let mut kept = Vec::new();
        f.ways.truncate(super::MAX_WAYS);
        f.ways.retain_mut(|w| {
            self.at = format!("ways, `{}`", w.id);
            w.id = slug(&w.id);
            w.title = self.text("title", &w.title, TITLE);
            w.when = self.texts("when", &w.when, PARAGRAPHS, LINE);
            w.steps = self.steps(&w.steps, &steps);
            let whole = [
                ("title", !w.title.is_empty()),
                ("steps", w.steps.len() >= LEAST_STEPS),
            ];
            let whole = self.has(&whole) && self.is_new(&mut ids, &w.id);
            kept.push(whole);
            whole
        });
        f.stretches.truncate(4);
        f.stretches.retain_mut(|s| {
            self.at = format!("stretches, \"{}\"", clean_text(&s.title));
            s.title = self.text("title", &s.title, 40);
            s.steps = self.steps(&s.steps, &steps);
            !s.title.is_empty() && !s.steps.is_empty()
        });
        f.ways_compared.truncate(4);
        f.ways_compared.retain_mut(|c| {
            self.at = format!("ways_compared, \"{}\"", clean_text(&c.question));
            c.question = self.text("question", &c.question, LINE);
            if c.answers.len() != kept.len() {
                self.fault("it needs one answer for each way");
                return false;
            }
            let mut keep = kept.iter();
            c.answers.retain(|_| keep.next() == Some(&true));
            c.answers = self.texts("answers", &c.answers, super::MAX_WAYS, LINE);
            !c.question.is_empty() && c.answers.len() == f.ways.len() && f.ways.len() > 1
        });
        // A step that no way takes is never told.
        f.steps
            .retain(|s| f.ways.iter().any(|w| w.steps.contains(&s.id)));
        let told = |id: &String| f.steps.iter().any(|s| s.id == *id);
        for stretch in &mut f.stretches {
            stretch.steps.retain(|id| told(id));
        }
        f.stretches.retain(|s| !s.steps.is_empty());
        f.actors
            .retain(|a| f.steps.iter().any(|s| s.from == a.id || s.to == a.id));

        let questions = f.steps.iter().filter(|s| !s.question.is_empty()).count();
        let worth = 3 * f.steps.len() + 2 * questions + 2 * f.ways.len();
        if f.ways.is_empty() {
            "the flow".clone_into(&mut self.at);
            self.fault(format!("it needs a way with {LEAST_STEPS} steps that hold"));
        }
        Checked {
            kept: (!f.ways.is_empty()).then_some(f),
            faults: self.faults,
            worth,
        }
    }

    /// The ids of steps that are there. One that was left out has its fault.
    fn steps(&mut self, ids: &[String], known: &HashSet<String>) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for id in ids {
            let id = slug(id);
            if known.contains(&id) && !out.contains(&id) {
                out.push(id);
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------

/// `place` without what is often put around its texts.
fn tidy_place(place: &Place) -> Place {
    let bare = |text: &str| clean_text(text).trim_matches('`').to_owned();
    let mut s = bare(&place.s);
    if let Some(at) = s.find(['(', '<']) {
        s.truncate(at);
    }
    let mut n = clean_text(&place.n);
    if n.chars().count() > 90 {
        n = shorten(&n, 90);
    }
    Place {
        f: tidy_path(&place.f),
        s,
        m: tidy_line(&place.m),
        n,
    }
}

fn tidy_path(path: &str) -> String {
    let path = clean_text(path);
    let path = path.trim_matches('`');
    path.strip_prefix("./").unwrap_or(path).to_owned()
}

/// The first line of `text` that says something, without the mark that a line
/// has in a block. The blanks inside it stay as they are.
fn tidy_line(text: &str) -> String {
    let lines = text.lines().map(str::trim);
    let line = lines.map(|l| l.strip_prefix("| ").unwrap_or(l).trim());
    let line = line.into_iter().find(|l| !l.is_empty()).unwrap_or("");
    line.trim_end_matches('…').to_owned()
}

/// `text` up to the end of a sentence, or of a word, within `max` characters.
fn shorten(text: &str, max: usize) -> String {
    let short: String = text.chars().take(max.saturating_sub(1)).collect();
    if let Some(end) = short.rfind(". ") {
        return short[..=end].to_owned();
    }
    let end = short.rfind(' ').unwrap_or(short.len());
    format!("{}…", short[..end].trim_end())
}

/// The `{1}` to `{9}` in a text, which point at places. When a place goes, its
/// number goes with it and the ones behind it move up.
struct Pins(Vec<Option<usize>>);

impl Pins {
    fn of<T>(places: &[Option<T>]) -> Self {
        let mut n = 0;
        let to = places.iter().map(|p| {
            p.as_ref().map(|_| {
                n += 1;
                n
            })
        });
        Self(to.collect())
    }

    /// `text` with its numbers changed. The numbers that no place ever had go to
    /// `astray`. Code in backticks stays as it is.
    fn text(&self, text: &str, astray: &mut Vec<usize>) -> String {
        let mut out = String::with_capacity(text.len());
        for (i, piece) in text.split('`').enumerate() {
            if i > 0 {
                out.push('`');
            }
            if i % 2 == 1 {
                out.push_str(piece);
                continue;
            }
            let mut rest = piece;
            while let Some(at) = rest.find('{') {
                let n = rest[at + 1..]
                    .split_once('}')
                    .and_then(|(n, _)| n.parse::<usize>().ok().filter(|_| n.len() == 1))
                    .filter(|n| *n > 0);
                let Some(n) = n else {
                    out.push_str(&rest[..=at]);
                    rest = &rest[at + 1..];
                    continue;
                };
                out.push_str(&rest[..at]);
                rest = &rest[at + 3..];
                match self.0.get(n - 1) {
                    Some(Some(new)) => out.push_str(&format!("{{{new}}}")),
                    gone => {
                        out.truncate(out.trim_end().len());
                        if gone.is_none() && !astray.contains(&n) {
                            astray.push(n);
                        }
                    }
                }
            }
            out.push_str(rest);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_moves_up_when_a_place_before_it_goes() {
        let pins = Pins::of(&[Some(()), None, Some(())]);
        let mut astray = Vec::new();
        let text = pins.text("`a` {1} calls `{2}` {2}, then {x} {3} {4}.", &mut astray);
        assert_eq!(text, "`a` {1} calls `{2}`, then {x} {2}.");
        assert_eq!(astray, [4]);
    }

    #[test]
    fn what_is_put_around_a_place_does_not_matter() {
        let place = tidy_place(&Place {
            f: " `./src/store.rs`".to_owned(),
            s: "`Store::save()`".to_owned(),
            m: "\n| let id  = self.next;\nmore".to_owned(),
            n: "a\nnote".to_owned(),
        });
        assert_eq!(place.f, "src/store.rs");
        assert_eq!(place.s, "Store::save");
        assert_eq!(place.m, "let id  = self.next;");
        assert_eq!(place.n, "a note");
    }

    #[test]
    fn a_long_text_ends_with_a_sentence_or_a_word() {
        assert_eq!(shorten("One two. Three four five.", 15), "One two.");
        assert_eq!(shorten("One two three four", 12), "One two…");
    }
}
