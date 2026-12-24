//! The `{1}` to `{9}` in a text, which point at the places beside it.

use std::cell::RefCell;
use std::collections::BTreeSet;

/// What the numbers in the texts of a stop become. A place that is gone takes
/// its number with it, and the ones behind it move up.
#[derive(Debug, Default)]
pub struct Pins {
    /// For each place, its new number.
    to: Vec<Option<usize>>,
    /// The numbers that no place ever had.
    astray: RefCell<BTreeSet<usize>>,
}

impl Pins {
    /// `None` stands for a place that is gone.
    pub fn of<T>(places: &[Option<T>]) -> Self {
        let mut n = 0;
        let to = places
            .iter()
            .map(|p| {
                p.as_ref().map(|_| {
                    n += 1;
                    n
                })
            })
            .collect();
        Self {
            to,
            ..Self::default()
        }
    }

    /// Takes every number out.
    pub fn none() -> Self {
        Self::default()
    }

    /// The numbers seen so far that point at nothing.
    pub fn astray(&self) -> Vec<usize> {
        self.astray.borrow().iter().copied().collect()
    }

    /// [`Pins::text`] of each.
    pub fn texts(&self, texts: &[String]) -> Vec<String> {
        texts.iter().map(|t| self.text(t)).collect()
    }

    /// `text` with its numbers changed. One that goes takes the space before it
    /// along. Code in backticks stays as it is.
    pub fn text(&self, text: &str) -> String {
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
            while let Some((before, n, after)) = next(rest) {
                rest = after;
                out.push_str(before);
                match self.to.get(n - 1) {
                    Some(Some(new)) => out.push_str(&format!("{{{new}}}")),
                    gone => {
                        out.truncate(out.trim_end().len());
                        if gone.is_none() {
                            self.astray.borrow_mut().insert(n);
                        }
                    }
                }
            }
            out.push_str(rest);
        }
        out
    }
}

/// The first number in `text`, with what is before and after it.
fn next(text: &str) -> Option<(&str, usize, &str)> {
    let (at, n) = text.match_indices('{').find_map(|(i, _)| {
        let mut chars = text[i + 1..].chars();
        let n = chars.next()?.to_digit(10).filter(|n| *n > 0)?;
        (chars.next()? == '}').then_some((i, n as usize))
    })?;
    Some((&text[..at], n, &text[at + 3..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_that_is_gone_takes_its_number_along() {
        let pins = Pins::of(&[Some(()), None, Some(())]);
        assert_eq!(
            pins.text("`a` {1} calls `b` {2}, then `c` {3}."),
            "`a` {1} calls `b`, then `c` {2}."
        );
        assert!(pins.astray().is_empty());
    }

    #[test]
    fn code_and_other_braces_stay() {
        let pins = Pins::of(&[None::<()>]);
        assert_eq!(
            pins.text("`{1}` is {x}, {0}, {12} or { 1 }"),
            "`{1}` is {x}, {0}, {12} or { 1 }"
        );
        assert_eq!(pins.text("é {1}"), "é");
    }

    #[test]
    fn a_number_without_a_place_is_told() {
        let pins = Pins::of(&[Some(())]);
        assert_eq!(pins.text("{2} and {1}"), " and {1}");
        assert_eq!(pins.astray(), [2]);
        assert_eq!(Pins::none().text("One {1}. Two {2}."), "One. Two.");
    }
}
