//! Who hears how far a long run of requests is.

/// Hears of requests that begin and end. Several can run at once.
pub trait Watch {
    /// How many requests are known by now, with those that have ended. It can
    /// grow while they run.
    fn known(&self, _total: usize) {}

    /// A request about `name` was sent.
    fn began(&self, _name: &str) {}

    /// It ended, with what came of it in a few words, and what was left out of its
    /// answer.
    fn ended(&self, _name: &str, _outcome: &str, _left_out: &[String]) {}
}

/// Nobody hears.
#[derive(Debug, Clone, Copy, Default)]
pub struct Quiet;

impl Watch for Quiet {}

/// `n` and `noun`, in the plural when it is not one.
pub fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

/// The first three of `names`, and how many more there are.
pub(crate) fn some_of<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let mut names = names.into_iter();
    let first: Vec<&str> = names.by_ref().take(3).collect();
    match names.count() {
        0 => first.join(", "),
        more => format!("{} and {more} more", first.join(", ")),
    }
}
