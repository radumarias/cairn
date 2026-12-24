//! What a trail file means: the part that reads one and the part that writes one
//! have to agree on it.

use std::cmp::Reverse;
use std::collections::BTreeSet;

/// Which of several lists of beginnings of paths `file` belongs to, such as
/// [`PictureBox::paths`](super::PictureBox::paths) of each box or
/// [`StackPart::paths`](super::StackPart::paths) of each part: the longest match
/// decides, and the first of equals. `None` when no list names it.
pub fn longest_match<'a>(
    lists: impl IntoIterator<Item = &'a [String]>,
    file: &str,
) -> Option<usize> {
    let longest = |paths: &[String]| {
        let names = paths.iter().filter(|p| file.starts_with(p.as_str()));
        names.map(String::len).max()
    };
    lists
        .into_iter()
        .map(longest)
        .enumerate()
        .filter_map(|(i, len)| Some((len?, Reverse(i))))
        .max()
        .map(|(_, Reverse(i))| i)
}

/// The `{1}` to `{9}` in the texts of a stop, which point at the places beside
/// it, and what they become. A place that is gone takes
/// its number with it, and the ones behind it move up.
#[derive(Debug, Default)]
pub struct Pins {
    /// For each place, its new number.
    to: Vec<Option<usize>>,
    /// The numbers that no place ever had.
    astray: BTreeSet<usize>,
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
        self.astray.iter().copied().collect()
    }

    /// [`Pins::text`] of each.
    pub fn texts(&mut self, texts: &[String]) -> Vec<String> {
        texts.iter().map(|t| self.text(t)).collect()
    }

    /// `text` with its numbers changed. One that goes takes the space before it
    /// along. Code in backticks stays as it is, and a backtick with no other one
    /// behind it, or with nothing up to the next one, begins none.
    pub fn text(&mut self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some((before, behind)) = rest.split_once('`') {
            self.prose(before, &mut out);
            out.push('`');
            match behind.find('`') {
                Some(end) if end > 0 => {
                    out.push_str(&behind[..=end]);
                    rest = &behind[end + 1..];
                }
                _ => rest = behind,
            }
        }
        self.prose(rest, &mut out);
        out
    }

    /// Adds `text`, which has no code in it, to `out`.
    fn prose(&mut self, text: &str, out: &mut String) {
        let mut rest = text;
        while let Some((before, n, after)) = next(rest) {
            rest = after;
            out.push_str(before);
            match self.to.get(n - 1) {
                Some(Some(new)) => out.push_str(&format!("{{{new}}}")),
                gone => {
                    out.truncate(out.trim_end().len());
                    if gone.is_none() {
                        self.astray.insert(n);
                    }
                }
            }
        }
        out.push_str(rest);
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
    fn the_longest_beginning_decides_where_a_file_is() {
        let lists = [
            vec!["src/".to_owned()],
            vec!["src/api/".to_owned(), "docs/".to_owned()],
            vec!["src/".to_owned()],
        ];
        let of = |file| longest_match(lists.iter().map(Vec::as_slice), file);
        assert_eq!(of("src/api/mod.rs"), Some(1));
        assert_eq!(of("src/main.rs"), Some(0), "the first of equals");
        assert_eq!(of("README.md"), None);
    }

    #[test]
    fn a_place_that_is_gone_takes_its_number_along() {
        let mut pins = Pins::of(&[Some(()), None, Some(())]);
        assert_eq!(
            pins.text("`a` {1} calls `b` {2}, then `c` {3}."),
            "`a` {1} calls `b`, then `c` {2}."
        );
        assert!(pins.astray().is_empty());
    }

    #[test]
    fn code_and_other_braces_stay() {
        let mut pins = Pins::of(&[None::<()>]);
        assert_eq!(
            pins.text("`{1}` is {x}, {0}, {12} or { 1 }"),
            "`{1}` is {x}, {0}, {12} or { 1 }"
        );
        assert_eq!(pins.text("é {1}"), "é");
    }

    #[test]
    fn code_needs_two_backticks() {
        let mut pins = Pins::of(&[None, Some(()), Some(())]);
        assert_eq!(
            pins.text("A lone ` before {2} and {7}."),
            "A lone ` before {1} and."
        );
        assert_eq!(pins.astray(), [7]);
        assert_eq!(pins.text("`{2}` {2} ` {3}"), "`{2}` {1} ` {2}");
        // Nothing is no code, so the second one begins it, as on the page.
        assert_eq!(pins.text("`` {2} `{3}"), "`` {2} `{2}");
    }

    #[test]
    fn a_number_without_a_place_is_told() {
        let mut pins = Pins::of(&[Some(())]);
        assert_eq!(pins.text("{2} and {1}"), " and {1}");
        pins.texts(&["{4}".to_owned(), "{2}".to_owned()]);
        assert_eq!(pins.astray(), [2, 4], "over all the texts");
        assert_eq!(Pins::none().text("One {1}. Two {2}."), "One. Two.");
    }
}
