// A synthetic repository of about 1,600 nodes for tests: answers getRepo,
// getHierarchy and getNode the way the server does, with links rolled up per
// level. It is deterministic. Used by the component tests and by Playwright.
// Types come from the schema itself so Playwright's type check does not pull in the Vite client.
import type { components } from "../../../api/schema";

type Schemas = components["schemas"];
type Node = Schemas["Node"];
type HierarchyItem = Schemas["HierarchyItem"];
type HierarchyView = Schemas["HierarchyView"];
type Link = Schemas["Link"];
type Confidence = Schemas["Confidence"];
type RepoSummary = Schemas["RepoSummary"];
type NodeDetail = Schemas["NodeDetail"];

interface Edge {
  source: string;
  target: string;
  relation: string;
  confidence: Confidence;
}

export interface Synthetic {
  repo: RepoSummary;
  nodeCount: number;
  hierarchy(id?: string | null): HierarchyView | null;
  node(id: string): NodeDetail | null;
}

export interface Shape {
  modules: number;
  /** Files per module. */
  files: number;
  /** Symbols per file. */
  symbols: number;
  /** Areas; the first `modules - areas` hold two modules, the rest one. */
  areas: number;
}

/** About 1,600 nodes in twelve areas: more than the map shows at the top. */
export const DEFAULT_SHAPE: Shape = { modules: 14, files: 8, symbols: 13, areas: 12 };

const STRENGTH: Record<Confidence, number> = { AMBIGUOUS: 0, INFERRED: 1, EXTRACTED: 2 };
const pad = (n: number) => String(n).padStart(2, "0");

export function synthetic(shape: Shape = DEFAULT_SHAPE): Synthetic {
  const { modules: MODULES, files: FILES, symbols: SYMBOLS, areas: AREAS } = shape;
  const items = new Map<string, HierarchyItem>();
  const nodes = new Map<string, Node>();
  /** Node id to its hierarchy chain, from the root down to the item that stands for it. */
  const chain = new Map<string, string[]>();
  const edges: Edge[] = [];

  const addItem = (item: HierarchyItem) => {
    items.set(item.id, item);
    items.get(item.parent ?? "")?.children.push(item.id);
  };
  const addNode = (id: string, label: string, kind: Node["kind"], file: string, line: number, path: string[]) => {
    nodes.set(id, {
      id,
      label,
      kind,
      file,
      span: { start: line, end: line + 2 },
      signature: null,
      doc: null,
      community: 0,
      content_hash: null,
      category: "code",
      complexity: null,
      summary: null,
    });
    chain.set(id, path);
  };

  addItem({ id: "repo", level: "repo", label: "synthetic", parent: null, children: [], node: null, counts: [] });
  for (const pkg of ["core", "cli"]) {
    addItem({ id: `pkg:${pkg}`, level: "package", label: pkg, parent: "repo", children: [], node: null, counts: [] });
  }
  for (let m = 0; m < MODULES; m++) {
    const mod = `mod:m${pad(m)}`;
    const pkg = m < MODULES / 2 ? "pkg:core" : "pkg:cli";
    addItem({ id: mod, level: "module", label: `m${pad(m)}`, parent: pkg, children: [], node: null, counts: [] });
    for (let f = 0; f < FILES; f++) {
      const path = `m${pad(m)}/f${f}.rs`;
      const fileNode = `m${pad(m)}_f${f}`;
      const file = `file:${path}`;
      addItem({ id: file, level: "file", label: `f${f}.rs`, parent: mod, children: [], node: fileNode, counts: [] });
      addNode(fileNode, `f${f}.rs`, "file", path, 1, ["repo", pkg, mod, file]);
      for (let s = 0; s < SYMBOLS; s++) {
        const id = `${fileNode}_s${s}`;
        const struct = s === 0 && (m * FILES + f) % 3 === 0;
        const label = struct ? `S${s}` : `s${s}()`;
        addItem({ id: `sym:${id}`, level: "symbol", label, parent: file, children: [], node: id, counts: [] });
        addNode(id, label, struct ? "struct" : "function", path, 3 + s * 4, ["repo", pkg, mod, file, `sym:${id}`]);
        if (struct) {
          const mid = `${id}_m`;
          addItem({ id: `sym:${mid}`, level: "symbol", label: ".m()", parent: `sym:${id}`, children: [], node: mid, counts: [] });
          addNode(mid, ".m()", "method", path, 4, ["repo", pkg, mod, file, `sym:${id}`, `sym:${mid}`]);
          edges.push({ source: id, target: mid, relation: "method", confidence: "EXTRACTED" });
        }
        if (s + 1 < SYMBOLS) {
          edges.push({ source: id, target: `${fileNode}_s${s + 1}`, relation: "calls", confidence: "EXTRACTED" });
        }
      }
      // Across files of one module: an inferred call.
      const sym = (n: number) => Math.min(n, SYMBOLS - 1);
      edges.push({
        source: `${fileNode}_s${sym(5)}`,
        target: `m${pad(m)}_f${(f + 1) % FILES}_s${sym(1)}`,
        relation: "calls",
        confidence: "INFERRED",
      });
      // Across modules: imports, and an ambiguous reference from odd modules.
      if (f === 0) {
        edges.push({ source: fileNode, target: `m${pad((m + 1) % MODULES)}_f0`, relation: "imports_from", confidence: "EXTRACTED" });
      }
      if (m % 2 === 1) {
        edges.push({
          source: `${fileNode}_s${sym(7)}`,
          target: `m${pad((m + 3) % MODULES)}_f${f}_s${sym(3)}`,
          relation: "references",
          confidence: "AMBIGUOUS",
        });
      }
    }
  }

  // Areas: the first two hold two modules each, the others one.
  const areaMembers: string[][] = [];
  for (let m = 0; m < MODULES; ) {
    const take = areaMembers.length < MODULES - AREAS ? 2 : 1;
    areaMembers.push(Array.from({ length: take }, (_, i) => `mod:m${pad(m + i)}`));
    m += take;
  }
  const memberArea = new Map<string, string>();
  areaMembers.forEach((ms, a) => ms.forEach((m) => memberArea.set(m, `area:a${pad(a)}`)));
  const areaOfNode = (id: string) => {
    for (const h of chain.get(id) ?? []) if (memberArea.has(h)) return memberArea.get(h)!;
    return null;
  };
  const sizes = new Map<string, number>();
  for (const id of nodes.keys()) {
    const a = areaOfNode(id);
    if (a) sizes.set(a, (sizes.get(a) ?? 0) + 1);
  }

  const rollup = (pairs: Iterable<[string, string, Edge]>): Link[] => {
    const links = new Map<string, Link>();
    for (const [a, b, e] of pairs) {
      if (a === b) continue;
      const key = JSON.stringify([a, b, e.relation]);
      const l = links.get(key);
      if (!l) links.set(key, { source: a, target: b, relation: e.relation, count: 1, confidence: e.confidence });
      else {
        l.count++;
        if (STRENGTH[e.confidence] < STRENGTH[l.confidence]) l.confidence = e.confidence;
      }
    }
    return [...links.values()];
  };

  const areaLinks = rollup(
    (function* () {
      for (const e of edges) {
        const a = areaOfNode(e.source);
        const b = areaOfNode(e.target);
        if (a && b) yield [a, b, e] as [string, string, Edge];
      }
    })(),
  );

  const repo: RepoSummary = {
    name: "synthetic",
    readme: null,
    graphify_version: "0.9.128",
    stats: { nodes: nodes.size, edges: edges.length, files: MODULES * FILES },
    root: "repo",
    areas: areaMembers.map((members, a) => ({
      id: `area:a${pad(a)}`,
      name: members.map((m) => m.slice(4)).join(" and "),
      members,
      size: sizes.get(`area:a${pad(a)}`) ?? 0,
      cohesion: 0.5,
      hubs: [],
      summary: null,
      complexity: null,
    })),
    area_links: areaLinks,
    entry_points: [],
    hubs: [],
    nodes: [],
  };

  const depthOf = (id: string) => {
    let d = 0;
    for (let p = items.get(id)?.parent; p; p = items.get(p)?.parent) d++;
    return d;
  };

  return {
    repo,
    nodeCount: nodes.size,
    hierarchy(id) {
      const item = items.get(id ?? "repo");
      if (!item) return null;
      const depth = depthOf(item.id);
      const links = rollup(
        (function* () {
          for (const e of edges) {
            const cs = chain.get(e.source)!;
            const ct = chain.get(e.target)!;
            const a = cs[depth + 1];
            const b = ct[depth + 1];
            if (cs[depth] === item.id && ct[depth] === item.id && a && b) yield [a, b, e] as [string, string, Edge];
          }
        })(),
      );
      const children = item.children.map((c) => items.get(c)!);
      const named = [item.node, ...children.map((c) => c.node)].filter((n): n is string => n !== null);
      return { item, children, links, nodes: [...new Set(named)].map((n) => nodes.get(n)!) };
    },
    node(id) {
      const node = nodes.get(id);
      if (!node) return null;
      return { node, ancestors: (chain.get(id) ?? []).map((h) => items.get(h)!) };
    },
  };
}

const notFound = (what: string) => ({ status: 404, body: JSON.stringify({ code: "not_found", message: `no ${what}` }) });

/** Answer one API request URL from the synthetic repository. */
export function syntheticResponse(s: Synthetic, url: URL): { status: number; body: string } {
  const op = url.pathname.split("/").at(-1);
  const id = url.searchParams.get("id");
  if (op === "repo") return { status: 200, body: JSON.stringify(s.repo) };
  if (op === "hierarchy") {
    const v = s.hierarchy(id);
    return v ? { status: 200, body: JSON.stringify(v) } : notFound(`item ${id}`);
  }
  if (op === "node" && id) {
    const n = s.node(id);
    return n ? { status: 200, body: JSON.stringify(n) } : notFound(`node ${id}`);
  }
  return notFound(`mock for ${url.pathname}`);
}

/** The same answers as a `MapApi` (see `../data.ts`), for component tests. */
export function syntheticApi(s: Synthetic): {
  repo(): Promise<RepoSummary>;
  hierarchy(id: string): Promise<HierarchyView>;
  node(id: string): Promise<NodeDetail>;
} {
  const answer = async <T>(v: T | null, what: string): Promise<T> => {
    if (v === null) throw new Error(`not found: ${what}`);
    return structuredClone(v);
  };
  return {
    repo: () => answer(s.repo, "repo"),
    hierarchy: (id) => answer(s.hierarchy(id), id),
    node: (id) => answer(s.node(id), id),
  };
}
