//! Questions, asked only while their answers hold.

use std::collections::HashSet;

use cairn_core::Span;
use cairn_core::trail::{Anchor, QuestionKind, StopQuestion};

use super::super::parse::QuestionDef;
use super::Composer;
use crate::trail::questions::blank;

impl Composer<'_> {
    /// A question whose answer still holds. `clicks` says whether the parts of
    /// the stack can be clicked.
    pub(super) fn question(&mut self, def: &QuestionDef, clicks: bool) -> Option<StopQuestion> {
        let mut q = blank(def.kind, def.text.clone(), def.why.clone());
        q.hint.clone_from(&def.hint);
        q.proof = self.find.every(&def.proof)?;
        let said = match def.kind {
            QuestionKind::Choose => {
                q.options.clone_from(&def.options);
                q.answers.clone_from(&def.answers);
                q.answers.sort_unstable();
                q.answers.dedup();
                let last = q.answers.last().map_or(0, |&a| a as usize);
                let some = !q.answers.is_empty() && q.answers.len() < q.options.len();
                (!some || last >= q.options.len())
                    .then_some("`answers` are the positions of the right `options`, not of all")
            }
            QuestionKind::Order => {
                q.options.clone_from(&def.options);
                (q.options.len() < 2).then_some("there is nothing to put in order")
            }
            QuestionKind::Line => {
                let (Some(at), Some(line)) = (&def.at, &def.line) else {
                    self.problem("a question for a line needs `at` and `line`");
                    return None;
                };
                let (at, line) = self.find.line_in(at, def.before, line)?;
                if q.proof.is_empty() {
                    let span = Span {
                        start: line,
                        end: line,
                    };
                    q.proof.push(Anchor {
                        span: Some(span),
                        node: None,
                        note: Some("this line".to_owned()),
                        ..at.clone()
                    });
                }
                q.at = Some(at);
                q.lines = vec![line];
                None
            }
            QuestionKind::File => {
                for file in &def.files {
                    self.find.file(file)?;
                }
                q.files.clone_from(&def.files);
                q.files.is_empty().then_some("there is no right file")
            }
            QuestionKind::Part => {
                q.parts = self.right_parts(def)?;
                let all = self.trail.stack.as_ref().map_or(0, |s| s.parts.len());
                if !clicks {
                    Some("a part can only be clicked where the stack is drawn")
                } else if q.parts.is_empty() {
                    Some("no part is right")
                } else if q.parts.len() == all {
                    Some("every part is right")
                } else {
                    None
                }
            }
        };
        // The reader sees no difference between them, and one is marked wrong.
        let mut seen = HashSet::new();
        let twice = !q.options.iter().all(|o| seen.insert(o.trim()));
        let said = said.or(twice.then_some("two of the `options` are the same"));
        if let Some(said) = said {
            self.problem(said);
            return None;
        }
        Some(q)
    }

    fn right_parts(&mut self, def: &QuestionDef) -> Option<Vec<String>> {
        for id in def.parts.iter().chain(&def.using) {
            if !self.has_part(id) {
                return None;
            }
        }
        let stack = self.trail.stack.as_ref()?;
        let right = if let Some(id) = &def.using {
            self.users(stack, id)
        } else if def.unused {
            self.unused(stack)
        } else {
            return Some(def.parts.clone());
        };
        let parts = stack.parts.iter().enumerate();
        let parts = parts.filter(|(i, _)| right.contains(i));
        Some(parts.map(|(_, p)| p.id.clone()).collect())
    }
}
