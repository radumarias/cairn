//! Lenient reading of NetworkX node-link JSON from one parsed [`Value`].
//!
//! The file is parsed once. Fields Cairn reads are taken from the `Value`
//! with a forgiving rule each (a field of an unexpected type is `None`, not an
//! error); everything else is kept in `extra`.

use cairn_core::{Error, Result};
use serde_json::{Map, Value};

pub(super) struct RawGraph {
    pub graph: Map<String, Value>,
    pub nodes: Vec<RawNode>,
    /// `links` entries followed by `edges` entries.
    pub links: Vec<Map<String, Value>>,
    /// Link entries that were not JSON objects.
    pub malformed_links: usize,
    pub hyperedges: Vec<Value>,
    pub extra: Map<String, Value>,
}

pub(super) struct RawNode {
    pub id: String,
    pub label: Option<String>,
    pub source_file: Option<String>,
    pub source_location: Option<String>,
    pub community: Option<u32>,
    pub external: bool,
    pub extra: Map<String, Value>,
}

pub(super) struct RawEdge {
    pub source: Option<String>,
    pub target: Option<String>,
    pub relation: Option<String>,
    pub confidence: Option<String>,
    pub confidence_score: Option<f64>,
    pub source_file: Option<String>,
    pub source_location: Option<String>,
    pub context: Option<String>,
    pub extra: Map<String, Value>,
}

/// An id written as text or as a number.
fn id_text(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn text(v: Option<&Value>) -> Option<String> {
    v?.as_str().map(str::to_owned)
}

/// `"L609"` as written, or a bare line number (some graphify passes write one).
fn location(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// A finite number, or a number written as text. Anything else is no score.
fn score(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
    .filter(|f| f.is_finite())
}

/// An array, with `null` or any other type as empty.
fn array(v: Option<Value>) -> Vec<Value> {
    match v {
        Some(Value::Array(a)) => a,
        _ => Vec::new(),
    }
}

/// Moves the keys in `keys` out of `o`, leaving the rest as `extra`.
fn take(o: &mut Map<String, Value>, keys: &[&str]) -> Vec<Option<Value>> {
    keys.iter().map(|k| o.remove(*k)).collect()
}

/// Reads the graph-level shape. Fails only if the document is not an object,
/// `nodes` or `links`/`edges` is neither an array nor `null`, or a node has
/// no usable id.
pub(super) fn read_graph(root: Value) -> Result<RawGraph> {
    let Value::Object(mut top) = root else {
        return Err(Error::InvalidGraph("graph.json: not an object".into()));
    };
    let kind_ok = |k: &str, top: &Map<String, Value>| match top.get(k) {
        None | Some(Value::Null | Value::Array(_)) => Ok(()),
        Some(_) => Err(Error::InvalidGraph(format!(
            "graph.json: `{k}` is not an array"
        ))),
    };
    for k in ["nodes", "links", "edges"] {
        kind_ok(k, &top)?;
    }
    let graph = match top.remove("graph") {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    let mut nodes = Vec::new();
    for n in array(top.remove("nodes")) {
        nodes.push(read_node(n)?);
    }
    let mut links = Vec::new();
    let mut malformed_links = 0;
    // graphify's clustered writer says `links`, its raw writer `edges`; take both.
    for key in ["links", "edges"] {
        for l in array(top.remove(key)) {
            match l {
                Value::Object(o) => links.push(o),
                _ => malformed_links += 1,
            }
        }
    }
    let hyperedges = array(top.remove("hyperedges"));
    Ok(RawGraph {
        graph,
        nodes,
        links,
        malformed_links,
        hyperedges,
        extra: top,
    })
}

fn read_node(v: Value) -> Result<RawNode> {
    let Value::Object(o) = v else {
        return Err(Error::InvalidGraph(
            "graph.json: a node is not an object".into(),
        ));
    };
    let mut extra = o;
    let [id, label, source_file, loc, community, external] = take(
        &mut extra,
        &[
            "id",
            "label",
            "source_file",
            "source_location",
            "community",
            "external",
        ],
    )
    .try_into()
    .expect("six keys");
    let id = id_text(id.as_ref())
        .ok_or_else(|| Error::InvalidGraph("graph.json: a node has no id".into()))?;
    Ok(RawNode {
        id,
        label: text(label.as_ref()),
        source_file: text(source_file.as_ref()),
        source_location: location(loc.as_ref()),
        community: community
            .and_then(|c| c.as_u64())
            .and_then(|c| u32::try_from(c).ok()),
        external: matches!(external, Some(Value::Bool(true))),
        extra,
    })
}

pub(super) fn read_edge(mut o: Map<String, Value>) -> RawEdge {
    let [
        source,
        target,
        src_marker,
        tgt_marker,
        relation,
        confidence,
        conf_score,
        source_file,
        loc,
        context,
    ] = take(
        &mut o,
        &[
            "source",
            "target",
            "_src",
            "_tgt",
            "relation",
            "confidence",
            "confidence_score",
            "source_file",
            "source_location",
            "context",
        ],
    )
    .try_into()
    .expect("ten keys");
    // graphify keeps the true direction of an edge in `_src`/`_tgt` when its
    // stored `source`/`target` may have been re-ordered; the markers win.
    let end = |marker: &Option<Value>, plain: &Option<Value>| {
        id_text(marker.as_ref())
            .filter(|s| !s.is_empty())
            .or_else(|| id_text(plain.as_ref()))
    };
    RawEdge {
        source: end(&src_marker, &source),
        target: end(&tgt_marker, &target),
        relation: text(relation.as_ref()),
        confidence: text(confidence.as_ref()),
        confidence_score: score(conf_score.as_ref()),
        source_file: text(source_file.as_ref()),
        source_location: location(loc.as_ref()),
        context: text(context.as_ref()),
        extra: o,
    }
}
