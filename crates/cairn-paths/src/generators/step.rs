//! Shared pieces of a step: ids, source spans, reading time, wording.

use cairn_core::{Node, NodeId, NodeKind, SourceSpan, Span};

/// No single step is estimated at more than this many minutes.
pub const MAX_STEP_MINUTES: u32 = 15;

/// How many lines of code a reader gets through in a minute, with the lesson
/// beside them. Code is read slower than prose; 40 lines is a careful pace.
const LINES_PER_MINUTE: u32 = 40;

/// The reading time of `lines` lines of code with their lesson: one minute
/// for the lesson, one more for every [`LINES_PER_MINUTE`] lines, capped at
/// [`MAX_STEP_MINUTES`].
pub fn minutes_for_lines(lines: u32) -> u32 {
    (1 + lines / LINES_PER_MINUTE).min(MAX_STEP_MINUTES)
}

/// The step id for `subject` on the path `path`.
pub(super) fn step_id(path: &str, subject: &str) -> String {
    format!("{path}/{subject}")
}

/// The code a node covers. `None` for a node with no file or no line.
pub(super) fn source_of(node: &Node) -> Option<SourceSpan> {
    let file = node.file.clone()?;
    let span = node.span?;
    Some(SourceSpan {
        file,
        span: well_formed(span),
    })
}

/// The span with `1 <= start <= end`, whatever the input held.
pub(super) fn well_formed(span: Span) -> Span {
    let start = span.start.max(1);
    Span {
        start,
        end: span.end.max(start),
    }
}

/// How many lines a span covers.
pub(super) fn lines(span: Span) -> u32 {
    let s = well_formed(span);
    s.end - s.start + 1
}

/// Whether a node is test code, as far as is known: a test, or in a test file.
pub(super) fn is_test(node: &Node) -> bool {
    node.kind == NodeKind::Test || node.category == cairn_core::NodeCategory::Test
}

/// A name for a node in prose: its label without a trailing `()`.
pub(super) fn name(node: &Node) -> &str {
    node.label.strip_suffix("()").unwrap_or(&node.label)
}

/// `a`, `a and b`, `a, b and c`, or `a, b, c and n more` past four.
pub(super) fn list(items: &[String]) -> String {
    const SHOWN: usize = 3;
    match items {
        [] => String::new(),
        [one] => one.clone(),
        _ if items.len() > SHOWN + 1 => format!(
            "{} and {} more",
            items[..SHOWN].join(", "),
            items.len() - SHOWN
        ),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// Why a step stands where it does, as a clause: `<verb> a and b, shown
/// before it`, then `in a cycle with c, read together` when it is in one, or
/// `alone` when neither applies.
pub(super) fn placement(verb: &str, deps: &[String], cycle: &[String], alone: &str) -> String {
    let mut parts = Vec::new();
    if !deps.is_empty() {
        parts.push(format!("{verb} {}, shown before it", list(deps)));
    }
    if !cycle.is_empty() {
        parts.push(format!("in a cycle with {}, read together", list(cycle)));
    }
    if parts.is_empty() {
        alone.to_owned()
    } else {
        parts.join("; ")
    }
}

/// The ids of `ids`, as owned node ids, with duplicates removed, order kept.
pub(super) fn dedup(ids: Vec<NodeId>) -> Vec<NodeId> {
    let mut seen = std::collections::HashSet::new();
    ids.into_iter().filter(|i| seen.insert(i.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_grow_with_lines_and_stop() {
        assert_eq!(minutes_for_lines(0), 1);
        assert_eq!(minutes_for_lines(39), 1);
        assert_eq!(minutes_for_lines(40), 2);
        assert_eq!(minutes_for_lines(10_000), MAX_STEP_MINUTES);
    }

    #[test]
    fn lists_read_as_prose() {
        let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        assert_eq!(list(&s(&[])), "");
        assert_eq!(list(&s(&["a"])), "a");
        assert_eq!(list(&s(&["a", "b"])), "a and b");
        assert_eq!(list(&s(&["a", "b", "c", "d"])), "a, b, c and d");
        assert_eq!(list(&s(&["a", "b", "c", "d", "e"])), "a, b, c and 2 more");
    }

    #[test]
    fn placement_never_contradicts_itself() {
        let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        assert_eq!(placement("uses", &[], &[], "first"), "first");
        assert_eq!(
            placement("uses", &s(&["a"]), &[], "first"),
            "uses a, shown before it"
        );
        assert_eq!(
            placement("uses", &[], &s(&["b"]), "first"),
            "in a cycle with b, read together"
        );
        assert_eq!(
            placement("uses", &s(&["a"]), &s(&["b"]), "first"),
            "uses a, shown before it; in a cycle with b, read together"
        );
    }

    #[test]
    fn spans_are_made_well_formed() {
        assert_eq!(
            well_formed(Span { start: 0, end: 0 }),
            Span { start: 1, end: 1 }
        );
        assert_eq!(
            well_formed(Span { start: 5, end: 2 }),
            Span { start: 5, end: 5 }
        );
        assert_eq!(lines(Span { start: 3, end: 7 }), 5);
    }
}
