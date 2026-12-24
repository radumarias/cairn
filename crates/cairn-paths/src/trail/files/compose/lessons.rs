//! Chapters and their stops.

use cairn_core::NodeId;
use cairn_core::trail::{
    Anchor, Chapter, Drawing, LanguageNote, Pins, PreparedAnswer, StageKind, Stop, TrailAuthor,
    Trap,
};

use super::super::parse::{ChapterDef, DrawingDef, Place, StopDef};
use super::{Composer, What};
use crate::atlas::sentence_of_text;
use crate::trail::chapters::minutes;

impl Composer<'_> {
    pub(super) fn chapter(&mut self, file: &str, def: &ChapterDef) -> Option<Chapter> {
        self.find.at(file, &def.id);
        if !self.takes(What::Chapter, "", &def.id) {
            return None;
        }
        let flow = def.flow.clone().filter(|id| {
            let known = self.trail.flows.iter().any(|f| f.id == *id);
            self.is_there(known, What::Flow, "", id)
        });
        let lacks = match def.stage {
            StageKind::Picture if self.trail.picture.is_none() => Some("a picture"),
            StageKind::Stack if self.trail.stack.is_none() => Some("a stack"),
            StageKind::Flow if flow.is_none() => Some("a flow"),
            _ => None,
        };
        if let Some(lacks) = lacks {
            self.problem(format!("the stage needs {lacks}, so it shows the code"));
        }
        let stage = if lacks.is_some() {
            StageKind::Code
        } else {
            def.stage
        };
        let drawing = def.drawing.as_ref().map(|d| self.drawing(d));
        let mut stops = Vec::new();
        for stop in &def.stops {
            self.find.at(file, &stop.id);
            if self.takes(What::Stop, "", &stop.id) {
                stops.extend(self.stop(stage, flow.as_deref(), stop));
            }
        }
        if stops.is_empty() {
            self.find.at(file, &def.id);
            self.problem("a chapter needs a stop");
            return None;
        }
        Some(Chapter {
            id: def.id.clone(),
            title: def.title.clone(),
            goal: def.goal.clone(),
            can: def.can.clone(),
            author: TrailAuthor::Written,
            aside: false,
            stage,
            flow: flow.filter(|_| stage == StageKind::Flow),
            explain: def.explain.clone(),
            sheet: def.sheet.clone(),
            drawing,
            stops,
        })
    }

    fn drawing(&mut self, def: &DrawingDef) -> Drawing {
        Drawing {
            kind: def.kind.clone(),
            data: self.find.within(&def.data),
        }
    }

    fn stop(&mut self, stage: StageKind, flow: Option<&str>, def: &StopDef) -> Option<Stop> {
        let told = def.step.as_ref().and_then(|id| {
            let flow = self
                .trail
                .flows
                .iter()
                .find(|f| Some(f.id.as_str()) == flow);
            let step = flow.and_then(|f| f.steps.iter().find(|s| s.id == *id));
            let (step, flow) = (step.cloned(), flow.map(|f| f.id.clone()));
            let within = flow.unwrap_or_default();
            self.is_there(step.is_some(), What::Step, &within, id);
            step
        });
        if stage == StageKind::Flow && told.is_none() {
            if def.step.is_none() {
                self.problem("on this stage a stop needs a `step`");
            }
            return None;
        }
        let Some(title) = def.title.clone().or(told.as_ref().map(|s| s.title.clone())) else {
            self.problem("a stop needs a title");
            return None;
        };

        // The places first: what is lost moves the `{n}` in the texts.
        let (parts, mut pins) = match &told {
            Some(step) if def.parts.is_empty() => {
                let note = Some(step.message.clone());
                let places = [step.at.clone().map(|at| Anchor { note, ..at })];
                (
                    places.iter().flatten().cloned().collect(),
                    Pins::of(&places),
                )
            }
            _ => self.parts(&def.parts),
        };
        let code = match (&def.code, &told) {
            (Some(code), _) => self.find.all(code),
            (None, Some(step)) if def.parts.is_empty() => step.at.clone().into_iter().collect(),
            (None, _) => parts.clone(),
        };
        // `{1}` in the texts of a step is where the step happens, which need not
        // be the first place of the stop.
        let at = told.as_ref().and_then(|s| s.at.as_ref());
        let first = at.filter(|at| {
            let first = parts.first();
            first.is_some_and(|p| (&p.file, p.span) == (&at.file, at.span))
        });
        let mut of_step = Pins::of(&[first]);
        let mut or_told = |own: &[String], told: Option<&Vec<String>>| match told {
            Some(told) if own.is_empty() => of_step.texts(told),
            _ => pins.texts(own),
        };
        let body = or_told(&def.body, told.as_ref().map(|s| &s.body));
        let deep = or_told(&def.deep, told.as_ref().map(|s| &s.deep));
        let short = match &def.short {
            Some(short) => pins.text(short),
            None => body
                .first()
                .and_then(|text| sentence_of_text(&Pins::none().text(text)))
                .unwrap_or_default(),
        };
        let comparison = def.comparison.as_ref().map(|text| pins.text(text));
        self.astray(&pins);

        let drawing = def.drawing.as_ref().map(|d| self.drawing(d));
        let boxes = self.boxes(stage, &def.boxes);
        let part = def
            .part
            .clone()
            .filter(|id| self.goes_with(stage, StageKind::Stack, "part") && self.has_part(id));
        let around = def
            .around
            .as_ref()
            .filter(|_| self.goes_with(stage, StageKind::Near, "around"));
        let around = around.cloned().and_then(|p| self.find.find(&p));
        let mut stop = Stop {
            id: def.id.clone(),
            title,
            short,
            body,
            deep,
            comparison,
            asks: self.asks(def),
            idea: self.idea(def),
            trap: self.trap(def),
            boxes,
            part,
            step: told.map(|s| s.id),
            around,
            reach_of: self.reach_of(def.reach_of.as_ref()),
            view: def.view,
            parts,
            code,
            question: None,
            drawing,
            minutes: 1.0,
        };
        if let Some(q) = &def.question {
            let clicks = stage == StageKind::Stack && stop.drawing.is_none();
            stop.question = self.question(q, clicks);
        }
        stop.minutes = minutes(&stop);
        Some(stop)
    }

    fn parts(&mut self, places: &[Place]) -> (Vec<Anchor>, Pins) {
        let found: Vec<Option<Anchor>> = places.iter().map(|p| self.find.find(p)).collect();
        let pins = Pins::of(&found);
        (found.into_iter().flatten().collect(), pins)
    }

    /// Whether the stage has a use for a key of the stop.
    fn goes_with(&mut self, stage: StageKind, needs: StageKind, key: &str) -> bool {
        // A stage that fell back to the code has its problem already.
        if stage != needs && stage != StageKind::Code {
            self.problem(format!("`{key}` has no meaning on this stage"));
        }
        stage == needs
    }

    fn boxes(&mut self, stage: StageKind, ids: &[String]) -> Vec<String> {
        if ids.is_empty() || !self.goes_with(stage, StageKind::Picture, "boxes") {
            return Vec::new();
        }
        let mut out = Vec::new();
        for id in ids {
            let boxes = self.trail.picture.iter().flat_map(|p| &p.boxes);
            let known = id == "*" || boxes.into_iter().any(|b| b.id == *id);
            if self.is_there(known, What::Box, "", id) {
                out.push(id.clone());
            }
        }
        out
    }

    pub(super) fn has_part(&mut self, id: &str) -> bool {
        let parts = self.trail.stack.iter().flat_map(|s| &s.parts);
        let known = parts.into_iter().any(|p| p.id == id);
        self.is_there(known, What::Part, "", id)
    }

    fn reach_of(&mut self, place: Option<&Place>) -> Option<NodeId> {
        let found = self.find.find(place?)?;
        if found.node.is_none() {
            self.problem("`reach_of` needs a symbol");
        }
        found.node
    }

    /// An answer rests on its places, so it goes when one of them does.
    fn asks(&mut self, def: &StopDef) -> Vec<PreparedAnswer> {
        let mut out = Vec::new();
        for ask in &def.asks {
            if let Some(proof) = self.find.every(&ask.proof) {
                out.push(PreparedAnswer {
                    question: ask.question.clone(),
                    answer: ask.answer.clone(),
                    proof,
                });
            }
        }
        out
    }

    fn idea(&mut self, def: &StopDef) -> Option<LanguageNote> {
        let idea = def.idea.as_ref()?;
        Some(LanguageNote {
            language: idea.language.clone(),
            title: idea.title.clone(),
            text: idea.text.clone(),
            at: idea.at.as_ref().and_then(|p| self.find.find(p)),
            author: TrailAuthor::Written,
        })
    }

    fn trap(&mut self, def: &StopDef) -> Option<Trap> {
        let trap = def.trap.as_ref()?;
        Some(Trap {
            said: trap.said.clone(),
            right: trap.right.clone(),
            at: self.find.find(&trap.at)?,
        })
    }
}
