// Prints a Markdown summary of a graphify graph.json: counts by relation, by
// confidence and by file type, and how many nodes carry a file and a line.
// Usage: node graph-summary.mjs <graph.json>
import { readFileSync } from "node:fs";

const file = process.argv[2];
if (!file) {
  console.error("usage: node graph-summary.mjs <graph.json>");
  process.exit(2);
}
const g = JSON.parse(readFileSync(file, "utf8"));
const nodes = g.nodes ?? [];
const links = g.links ?? g.edges ?? [];
const count = (items, key) => {
  const m = new Map();
  for (const it of items) {
    const k = String(key(it) ?? "(none)");
    m.set(k, (m.get(k) ?? 0) + 1);
  }
  return [...m].sort((a, b) => b[1] - a[1]).map(([k, n]) => `${k}: ${n}`).join(", ");
};
const out = [
  "### Real graphify graph of rust-notes",
  "",
  `- graph attributes: \`${JSON.stringify(g.graph ?? {})}\``,
  `- top-level keys: ${Object.keys(g).join(", ")}`,
  `- nodes: ${nodes.length}; edges: ${links.length}`,
  `- nodes with source_file: ${nodes.filter((n) => n.source_file).length}; with source_location: ${nodes.filter((n) => n.source_location).length}`,
  `- node keys: ${count(nodes.flatMap((n) => Object.keys(n)), (k) => k)}`,
  `- node file_type: ${count(nodes, (n) => n.file_type)}`,
  `- edge relation: ${count(links, (e) => e.relation)}`,
  `- edge confidence: ${count(links, (e) => e.confidence)}`,
  "",
  "<details><summary>Nodes (id, label, source_file, source_location)</summary>",
  "",
  "```",
  ...nodes.map((n) => [n.id, n.label, n.source_file, n.source_location].join(" | ")),
  "```",
  "</details>",
  "",
];
console.log(out.join("\n"));
