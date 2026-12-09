import type { Schemas } from "../../api/client";

type Edge = Schemas["Edge"];
type Node = Schemas["Node"];

export interface Link {
  edge: Edge;
  /** `out` when the opened node is the source. */
  direction: "out" | "in";
  other: Node | undefined;
  otherId: string;
}

export interface Group {
  relation: string;
  links: Link[];
}

/** Edges that touch `id`, grouped by relation in first-seen order, strongest confidence first. */
export function groupByRelation(id: string, nodes: Node[], edges: Edge[]): Group[] {
  const byId = new Map(nodes.map((n) => [n.id, n]));
  const rank = { EXTRACTED: 0, INFERRED: 1, AMBIGUOUS: 2 } as const;
  const groups = new Map<string, Link[]>();
  for (const edge of edges) {
    const out = edge.source === id;
    const otherId = out ? edge.target : edge.source;
    const list = groups.get(edge.relation) ?? [];
    list.push({ edge, direction: out ? "out" : "in", other: byId.get(otherId), otherId });
    groups.set(edge.relation, list);
  }
  return [...groups].map(([relation, links]) => ({
    relation,
    links: links.sort((a, b) => rank[a.edge.confidence] - rank[b.edge.confidence]),
  }));
}
