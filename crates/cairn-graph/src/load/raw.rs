//! Serde model of NetworkX node-link JSON. Unknown fields are kept in `extra`.

use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};

/// Only the graph-level attributes. Read before anything else so the schema
/// version is checked before the nodes and edges have to parse: a graph in
/// another schema is refused as such, not as malformed.
#[derive(Debug, Deserialize)]
pub(super) struct RawHeader {
    #[serde(default)]
    pub graph: Value,
}

#[derive(Debug, Deserialize)]
pub(super) struct RawGraph {
    /// Graph-level attributes (`schema_version`, `graphify_version`, ...).
    #[serde(default)]
    pub graph: Map<String, Value>,
    #[serde(default)]
    pub nodes: Vec<RawNode>,
    /// networkx before 3.4 writes `links`, later versions `edges`.
    #[serde(default, alias = "edges")]
    pub links: Vec<RawEdge>,
    #[serde(default)]
    pub hyperedges: Vec<Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
pub(super) struct RawNode {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub source_file: Option<String>,
    #[serde(default, deserialize_with = "location")]
    pub source_location: Option<String>,
    #[serde(default)]
    pub community: Option<u32>,
    #[serde(default, deserialize_with = "flag")]
    pub external: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
pub(super) struct RawEdge {
    pub source: String,
    pub target: String,
    #[serde(default)]
    pub relation: Option<String>,
    #[serde(default)]
    pub confidence: Option<String>,
    #[serde(default, deserialize_with = "score")]
    pub confidence_score: Option<f64>,
    #[serde(default)]
    pub source_file: Option<String>,
    #[serde(default, deserialize_with = "location")]
    pub source_location: Option<String>,
    #[serde(default)]
    pub context: Option<String>,
    /// `weight`, `also_seen` (the other sites of a collapsed edge), ...
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `"L609"` as written, or a bare line number (some graphify passes write one).
/// Anything else is no location rather than a graph that fails to load.
fn location<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) => Some(s),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

/// `true` only for JSON `true`; `null` or any other value is `false`.
fn flag<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(matches!(Value::deserialize(d)?, Value::Bool(true)))
}

/// A number, or a number written as text. Anything else is no score.
fn score<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
    .filter(|f: &f64| f.is_finite()))
}
