//! Flows and the jobs their steps are part of.

use cairn_core::trail::{
    FlowActor, FlowPhase, FlowWay, Purpose, TrailAuthor, TrailFlow, TrailStep,
};

use super::super::parse::{FlowDef, PurposeDef, StepDef, WayDef};
use super::super::pins::Pins;
use super::{Composer, What};

impl Composer<'_> {
    pub(super) fn purpose(&mut self, file: &str, def: &PurposeDef) -> Option<Purpose> {
        self.find.at(file, &def.id);
        self.takes(What::Purpose, "", &def.id).then(|| Purpose {
            id: def.id.clone(),
            title: def.title.clone(),
            summary: def.summary.clone(),
            rule: def.rule.clone(),
            code: self.find.all(&def.code),
        })
    }

    pub(super) fn flow(&mut self, file: &str, def: &FlowDef) -> Option<TrailFlow> {
        self.find.at(file, &def.id);
        if !self.takes(What::Flow, "", &def.id) {
            return None;
        }
        let mut actors = Vec::new();
        for a in &def.actors {
            if self.takes(What::Actor, &def.id, &a.id) {
                actors.push(FlowActor {
                    id: a.id.clone(),
                    title: a.title.clone(),
                    words: a.words.clone(),
                });
            }
        }
        let mut steps: Vec<TrailStep> = Vec::new();
        for step in &def.steps {
            self.find.at(file, &format!("{}/{}", def.id, step.id));
            if self.takes(What::Step, &def.id, &step.id) {
                steps.extend(self.step(def, &actors, step));
            }
        }
        let known = |c: &mut Self, ids: &[String]| -> Vec<String> {
            let mut out = Vec::new();
            for id in ids {
                let there = steps.iter().any(|s| s.id == *id);
                if c.is_there(there, What::Step, &def.id, id) {
                    out.push(id.clone());
                }
            }
            out
        };
        let (mut ways, mut kept) = (Vec::new(), Vec::new());
        for way in &def.ways {
            self.find.at(file, &format!("{}/{}", def.id, way.id));
            let steps = known(self, &way.steps);
            let whole = self.takes(What::Way, &def.id, &way.id) && !steps.is_empty();
            kept.push(whole);
            if whole {
                ways.push(way_of(way, steps));
            }
        }
        self.find.at(file, &def.id);
        if ways.is_empty() {
            self.problem("a flow needs a way with a step");
            return None;
        }
        let mut phases = Vec::new();
        for phase in &def.phases {
            let steps = known(self, &phase.steps);
            if !steps.is_empty() {
                phases.push(FlowPhase {
                    title: phase.title.clone(),
                    steps,
                });
            }
        }
        let mut comparisons = Vec::new();
        for comparison in &def.comparisons {
            if comparison.answers.len() == def.ways.len() {
                let mut comparison = comparison.clone();
                let mut keep = kept.iter();
                comparison.answers.retain(|_| keep.next() == Some(&true));
                comparisons.push(comparison);
            } else {
                self.problem(format!(
                    "\"{}\" has not one answer for each way",
                    comparison.question
                ));
            }
        }
        Some(TrailFlow {
            id: def.id.clone(),
            title: def.title.clone(),
            ask: def.ask.clone(),
            author: TrailAuthor::Written,
            actors,
            steps,
            ways,
            phases,
            comparisons,
        })
    }

    fn step(&mut self, flow: &FlowDef, actors: &[FlowActor], def: &StepDef) -> Option<TrailStep> {
        for id in [&def.from, &def.to] {
            let known = actors.iter().any(|a| a.id == *id);
            if !self.is_there(known, What::Actor, &flow.id, id) {
                return None;
            }
        }
        let at = self.find.find(&def.at);
        let pins = Pins::of(std::slice::from_ref(&at));
        let purpose = def.purpose.clone().filter(|id| {
            let known = self.trail.purposes.iter().any(|p| p.id == *id);
            self.is_there(known, What::Purpose, "", id)
        });
        let step = TrailStep {
            id: def.id.clone(),
            from: def.from.clone(),
            to: def.to.clone(),
            returns: def.returns,
            message: def.message.clone(),
            title: def.title.clone(),
            body: pins.texts(&def.body),
            deep: pins.texts(&def.deep),
            at,
            purpose,
        };
        self.astray(&pins);
        Some(step)
    }

    /// Says which `{n}` of the last texts point at nothing.
    pub(super) fn astray(&mut self, pins: &Pins) {
        for n in pins.astray() {
            self.problem(format!(
                "`{{{n}}}` is in the text, and there is no place {n}"
            ));
        }
    }
}

fn way_of(def: &WayDef, steps: Vec<String>) -> FlowWay {
    FlowWay {
        id: def.id.clone(),
        title: def.title.clone(),
        when: def.when.clone(),
        steps,
    }
}
