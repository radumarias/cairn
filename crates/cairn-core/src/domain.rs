//! The domain view: what the product does, in its own words, tied to the code.
//!
//! A local agent proposes the domains and flows. Cairn keeps a claim only
//! when it cites nodes that exist, so every card of the view leads to code.
//! With no agent there is no domain view; nothing else depends on it.

use serde::{Deserialize, Serialize};

use crate::graph::Summary;
use crate::id::{DomainId, FlowId, NodeId};

/// One part of what the product does, such as "Checkout", and the code that
/// models it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Domain {
    /// The domain's id.
    pub id: DomainId,
    /// The domain's name, in the product's own words.
    pub name: String,
    /// One line that says what the domain is responsible for. Its source is
    /// always [`SummarySource::Agent`](crate::SummarySource::Agent).
    pub summary: Summary,
    /// The nodes that model the domain, most central first. The name and the
    /// summary rest on them. Never empty: a domain that cites no existing node
    /// is dropped.
    pub entities: Vec<NodeId>,
}

/// Something the product does from start to end, such as "Place an order",
/// as steps through the domains.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainFlow {
    /// The flow's id.
    pub id: FlowId,
    /// The flow's name.
    pub name: String,
    /// The steps, in the order they happen. Never empty: a flow with no step
    /// left is dropped.
    pub steps: Vec<FlowStep>,
}

/// One thing that happens in a [`DomainFlow`], and the code that does it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowStep {
    /// What happens, in one sentence of plain text.
    pub text: String,
    /// The domain the step happens in. A step is dropped with its domain.
    /// Two steps in a row in different domains are where a flow crosses from
    /// one domain to the other.
    pub within: DomainId,
    /// The nodes the sentence rests on, most important first. Never empty: a
    /// step that cites no existing node is dropped.
    pub cites: Vec<NodeId>,
}
