//! What Cairn itself says when there are no words of an agent to show: why,
//! and what the graph knows about the question. No model writes any of it.

use cairn_core::api::Direction;
use cairn_core::{Citation, Confidence, Node, NodeId, Relation, Sentence, SummarySource};

use super::retrieve::{Basis, Retrieval};
use super::{Author, CannotTell, Outcome, Paragraph, Reply};
use crate::narration::cite::clean_text;
use crate::narration::input::kind_word;

/// Most nodes named in one list.
const MAX_NAMED: usize = 3;

/// Cairn's reply to a question whose `outcome` holds none of the agent's.
pub(super) fn reply(r: &Retrieval, outcome: &Outcome) -> Reply {
    let why = match outcome {
        Outcome::NoAgent => vec![
            "No local agent is ready, so this comes from the graph alone.".to_owned(),
            "Choose an agent or sign in to one under Settings, then ask again for a full answer."
                .to_owned(),
        ],
        Outcome::CannotTell(CannotTell::NothingRetrieved) if r.is_empty() => {
            vec!["There is nothing in this repository that can be shown or asked about.".to_owned()]
        }
        Outcome::CannotTell(CannotTell::NothingRetrieved) => vec![
            "Nothing in the code has a name like the words you used, and no local agent is ready \
             to work out what you mean."
                .to_owned(),
            "Try the name of a function, a type or a file, or sign in to an agent under Settings."
                .to_owned(),
        ],
        Outcome::CannotTell(CannotTell::NoSource) => vec![
            "The graph knows names like these, but none of them has source in this repository \
             that can be read."
                .to_owned(),
        ],
        Outcome::AgentFailed { reason, .. } => vec![
            format!("Your agent could not answer: {reason}."),
            "This is what the graph knows without it.".to_owned(),
        ],
        Outcome::NoCitedSentence { .. } => vec![
            "Your agent answered, but nothing it said rests on code it was shown, so the answer \
             is left out."
                .to_owned(),
            "Asking again, or with the name of a function or a file, often helps.".to_owned(),
        ],
        // An answer brings its own words; only one without any gets here.
        Outcome::CannotTell(CannotTell::NotInGraph { .. }) | Outcome::Answered { .. } => vec![
            "Your agent read the code that matches and says the answer is not in it.".to_owned(),
            "Asking with the name of a function or a file often helps.".to_owned(),
        ],
    };
    let why = why.into_iter().map(|text| Sentence {
        text,
        citations: Vec::new(),
    });
    let mut paragraphs = vec![Paragraph {
        sentences: why.collect(),
    }];
    let sentences = graph(r);
    if !sentences.is_empty() {
        paragraphs.push(Paragraph { sentences });
    }
    Reply {
        author: Author::Cairn,
        paragraphs,
    }
}

/// What the graph knows: the best match and what is around it, then the
/// other matches.
fn graph(r: &Retrieval) -> Vec<Sentence> {
    let seeds: Vec<&Node> = r
        .seeds
        .iter()
        .filter_map(|id| r.node(id))
        .filter(|n| n.file.is_some())
        .collect();
    // The answer is about what the question names, also when something else is open.
    let named = match &r.basis {
        Basis::Named(id) => seeds.iter().position(|n| n.id == *id),
        _ => None,
    };
    let mut others = seeds;
    if others.is_empty() {
        return Vec::new();
    }
    let first = others.remove(named.unwrap_or(0));
    let at = cite(first);
    let sentence = |text: String| Sentence {
        text,
        citations: at.clone(),
    };
    let what = format!("{}, {} in {}", name(first), kind(first), file(first));
    let mut out = vec![sentence(match &r.basis {
        Basis::Open if r.about.contains(&first.id) => format!("You have {what} open."),
        Basis::Open | Basis::Named(_) => format!("The closest match is {what}."),
        Basis::Conversation => format!("We were talking about {what}."),
        Basis::Overview | Basis::Outside => {
            format!("A good place to start is {what}: it is one of the best connected places.")
        }
    })];
    if let Some(s) = &first.summary {
        let text = clean_text(&s.text);
        let text = text.trim_end_matches('.');
        if !text.is_empty() {
            out.push(sentence(match s.source {
                SummarySource::DocComment => format!("Its own comment says: {text}."),
                _ => format!("{text}."),
            }));
        }
    }
    for (way, sure, says) in [
        (Direction::Out, Confidence::Extracted, "it calls"),
        (Direction::Out, Confidence::Inferred, "it probably calls"),
        (Direction::In, Confidence::Extracted, "it is called by"),
        (
            Direction::In,
            Confidence::Inferred,
            "it is probably called by",
        ),
    ] {
        if let Some(list) = names(&linked(r, &first.id, way, sure)) {
            // The subgraph is a part of the graph: there can be more.
            let text = format!("In the code looked at here, {says} {list}.");
            out.push(sentence(text));
        }
    }
    if let Some(list) = names(&others) {
        out.push(Sentence {
            text: format!("Also worth a look: {list}."),
            citations: others
                .iter()
                .take(MAX_NAMED)
                .flat_map(|n| cite(n))
                .collect(),
        });
    }
    out
}

/// The nodes of the subgraph that `id` calls, or with [`Direction::In`] the
/// ones that call it, by the calls the graph is `sure` of to that degree.
fn linked<'r>(r: &'r Retrieval, id: &NodeId, way: Direction, sure: Confidence) -> Vec<&'r Node> {
    let mut out: Vec<&Node> = Vec::new();
    for e in &r.subgraph.edges {
        if e.relation.as_str() != Relation::CALLS || e.confidence != sure || e.source == e.target {
            continue;
        }
        let (near, far) = match way {
            Direction::In => (&e.target, &e.source),
            _ => (&e.source, &e.target),
        };
        if near == id
            && let Some(n) = r.node(far)
            && !out.iter().any(|o| o.id == n.id)
        {
            out.push(n);
        }
    }
    out
}

/// `` `a`, `b` and `c` ``, at most [`MAX_NAMED`] and then "and more"; `None`
/// for an empty list.
fn names(nodes: &[&Node]) -> Option<String> {
    let names: Vec<String> = nodes.iter().take(MAX_NAMED).map(|n| name(n)).collect();
    let (last, rest) = names.split_last()?;
    Some(if nodes.len() > MAX_NAMED {
        format!("{} and more", names.join(", "))
    } else if rest.is_empty() {
        last.clone()
    } else {
        format!("{} and {last}", rest.join(", "))
    })
}

/// `text` between the marks that make it code.
fn code(text: &str) -> String {
    format!("`{}`", clean_text(text).replace('`', "'"))
}

fn name(n: &Node) -> String {
    code(&n.label)
}

fn file(n: &Node) -> String {
    code(n.file.as_deref().unwrap_or_default())
}

/// `a function`, `an enum`.
fn kind(n: &Node) -> String {
    let kind = kind_word(n.kind);
    let article = if kind.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    format!("{article} {kind}")
}

/// The first line of `n`.
fn cite(n: &Node) -> Vec<Citation> {
    n.file
        .iter()
        .zip(n.span)
        .map(|(file, span)| Citation {
            file: file.clone(),
            line: span.start.max(1),
        })
        .collect()
}
