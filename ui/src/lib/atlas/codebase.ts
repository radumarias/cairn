/**
 * One codebase as the Learn, Explore and Flows views see it: the atlas and the
 * trail, with the lookups the views need. Every list that the filters, the
 * legend and the chips show is worked out from what was loaded; nothing here
 * knows which codebase it is.
 */
import type { Schemas } from "../../api/client";
import type { Hit } from "./camera";
import type { Category, Kind } from "./labels";
import { relationName, sureOf } from "./labels";

export type Anchor = Schemas["Anchor"];
export type Stop = Schemas["Stop"];
export type Chapter = Schemas["Chapter"];
export type TrailFlow = Schemas["TrailFlow"];
export type TrailStep = Schemas["TrailStep"];
export type Trail = Schemas["Trail"];
export type Atlas = Schemas["Atlas"];
export type Span = Schemas["Span"];

/** A place to show: a file, and the lines meant. `null` lines mean the whole file. */
export interface Place {
  file: string;
  span: Span | null;
  node?: string | null;
  note?: string | null;
}

export interface CodeFile {
  /** The position among the files. */
  i: number;
  path: string;
  /** The last part of the path. */
  name: string;
  /** As much of the end of the path as it takes to tell it from every other file. */
  short: string;
  /** The name on the map: the last part, with its folder where the name alone says nothing. */
  tile: string;
  category: Category;
  layer: number;
  group: number;
  lines: number;
  /** 0 simple, 1 moderate, 2 complex, -1 not rated. */
  level: number;
  summary: string | null;
  node: string | null;
  inGraph: boolean;
  /** Days before the newest commit; `null` when git does not know. */
  changed: number | null;
  symbols: CodeSymbol[];
}

export interface CodeSymbol {
  /** The position among all symbols. */
  i: number;
  id: string;
  file: number;
  name: string;
  /** With its owner: `Store::open`. */
  full: string;
  kind: Kind;
  start: number;
  end: number;
  level: number;
  summary: string | null;
  signature: string | null;
  owner: string | null;
}

/** A link between two things. An end from 0 up is a symbol, below 0 the file `-1 - end`. */
export interface Link {
  from: number;
  to: number;
  /** The position in `Codebase.relations`. */
  relation: number;
  /** 0 read from the code, 1 worked out, 2 unclear. */
  sure: number;
  /** From 0 to 1. */
  score: number;
  /** The line in the file of `from`; 0 when it is not known. */
  line: number;
}

export interface Layer {
  i: number;
  id: string;
  title: string;
  summary: string;
  row: number;
  files: CodeFile[];
}

export interface Group {
  i: number;
  layer: number;
  title: string;
  path: string;
  files: CodeFile[];
}

/** A stop and where it stands. */
export interface StopAt {
  chapter: Chapter;
  stop: Stop;
  index: number;
}

const LEVEL: Record<Schemas["Complexity"], number> = { simple: 0, moderate: 1, complex: 2 };
const levelOf = (c: Schemas["Complexity"] | null) => (c === null ? -1 : LEVEL[c]);

/** Names that say nothing without the folder they are in. */
const PLAIN = new Set(["mod.rs", "lib.rs", "main.rs", "Cargo.toml", "README.md", "package.json", "index.ts", "index.tsx", "index.js", "__init__.py", "__main__.py", "Route.svelte"]);
/** Of those, the ones that stand for their folder. */
const FOLDER = new Set(["mod.rs", "index.ts", "index.tsx", "index.js", "__init__.py"]);

function shorten(path: string, seen: Map<string, number>): string {
  const parts = path.split("/");
  let k = FOLDER.has(parts.at(-1)!) ? 2 : 1;
  while (k < parts.length && (seen.get(parts.slice(-k).join("/")) ?? 0) > 1) k++;
  return parts.slice(-k).join("/");
}

function tileOf(path: string): string {
  const parts = path.split("/");
  const name = parts.at(-1)!;
  return PLAIN.has(name) && parts.length > 1 ? parts.slice(-2).join("/").replace(/^src\//, "") : name;
}

/** How often each end of a path occurs. */
function endings(files: { path: string }[]): Map<string, number> {
  const seen = new Map<string, number>();
  for (const { path } of files) {
    const parts = path.split("/");
    for (let k = 1; k <= parts.length; k++) {
      const end = parts.slice(-k).join("/");
      seen.set(end, (seen.get(end) ?? 0) + 1);
    }
  }
  return seen;
}

export class Codebase {
  readonly name: string;
  readonly commit: string | null;
  readonly files: CodeFile[];
  readonly symbols: CodeSymbol[] = [];
  readonly links: Link[] = [];
  readonly layers: Layer[];
  readonly groups: Group[];
  /** What the relations mean to a reader; several relations can share a name. */
  readonly relations: string[];
  /** The links that arrive at each symbol, and those that leave it. */
  readonly into: Link[][];
  readonly from: Link[][];
  readonly entryPoints: number[];
  /** The length of the longest file. */
  readonly longest: number;

  readonly trail: Trail;
  /** The chapters to walk, and those that go deeper beside them. */
  readonly main: Chapter[];
  readonly aside: Chapter[];
  readonly stops = new Map<string, StopAt>();
  /** The stops that show each file. */
  readonly inTrail = new Map<number, string[]>();

  private readonly byPath: Map<string, CodeFile>;
  private readonly byNode: Map<string, CodeSymbol>;

  constructor(atlas: Atlas, trail: Trail) {
    this.name = atlas.name;
    this.commit = atlas.commit;
    this.entryPoints = atlas.entry_points;
    this.layers = atlas.layers.map((l, i) => ({ i, id: l.id, title: l.title, summary: l.summary, row: l.row, files: [] }));
    this.groups = atlas.groups.map((g, i) => ({ i, layer: g.layer, title: g.title, path: g.path, files: [] }));
    const seen = endings(atlas.files);
    this.files = atlas.files.map((f, i) => {
      const file: CodeFile = {
        i,
        path: f.path,
        name: f.path.slice(f.path.lastIndexOf("/") + 1),
        short: shorten(f.path, seen),
        tile: tileOf(f.path),
        category: f.category,
        layer: f.layer,
        group: f.group,
        lines: f.lines,
        level: levelOf(f.complexity),
        summary: f.summary,
        node: f.node,
        inGraph: f.in_graph,
        changed: f.changed_days,
        symbols: [],
      };
      for (const s of f.symbols) {
        const symbol: CodeSymbol = {
          i: this.symbols.length,
          id: s.id,
          file: i,
          name: s.name,
          full: s.owner && s.owner !== s.name ? `${s.owner}::${s.name}` : s.name,
          kind: s.kind,
          start: s.span.start,
          end: s.span.end,
          level: levelOf(s.complexity),
          summary: s.summary,
          signature: s.signature,
          owner: s.owner,
        };
        file.symbols.push(symbol);
        this.symbols.push(symbol);
      }
      this.layers[f.layer]?.files.push(file);
      this.groups[f.group]?.files.push(file);
      return file;
    });
    this.longest = Math.max(1, ...this.files.map((f) => f.lines));
    this.byPath = new Map(this.files.map((f) => [f.path, f]));
    this.byNode = new Map(this.symbols.map((s) => [s.id, s]));

    const l = atlas.links;
    this.relations = l.relations.map(relationName);
    const sure = l.confidences.map(sureOf);
    this.into = this.symbols.map(() => []);
    this.from = this.symbols.map(() => []);
    for (let k = 0; k < l.source.length; k++) {
      const link: Link = {
        from: l.source[k]!,
        to: l.target[k]!,
        relation: l.relation[k]!,
        sure: sure[l.confidence[k]!] ?? 2,
        // Hundredths on the wire.
        score: l.score[k]! / 100,
        line: l.line[k]!,
      };
      this.links.push(link);
      if (link.to >= 0) this.into[link.to]?.push(link);
      if (link.from >= 0) this.from[link.from]?.push(link);
    }

    this.trail = { ...trail, flows: trail.flows.map((f) => (f.phases.length ? f : { ...f, phases: this.stretches(f) })) };
    this.main = trail.chapters.filter((c) => !c.aside);
    this.aside = trail.chapters.filter((c) => c.aside);
    for (const chapter of trail.chapters) {
      chapter.stops.forEach((stop, index) => {
        this.stops.set(stop.id, { chapter, stop, index });
        for (const { file } of stop.parts) {
          const i = this.byPath.get(file)?.i;
          if (i === undefined) continue;
          const list = this.inTrail.get(i) ?? [];
          if (!list.includes(stop.id)) list.push(stop.id);
          this.inTrail.set(i, list);
        }
      });
    }
  }

  /** A flow nobody has divided is divided where it enters another layer. Nothing, when that says nothing. */
  private stretches(flow: TrailFlow): TrailFlow["phases"] {
    const steps = new Map(flow.steps.map((s) => [s.id, s]));
    const usual = flow.ways[0]?.steps ?? [];
    const phases: TrailFlow["phases"] = [];
    for (const id of usual) {
      const at = steps.get(id)?.at;
      const layer = at && this.layers[this.file(at.file)?.layer ?? -1];
      const last = phases.at(-1);
      if (last && (!layer || layer.title === last.title)) last.steps.push(id);
      else phases.push({ title: layer?.title ?? "", steps: [id] });
    }
    return phases.length > 1 && phases.length < usual.length && phases[0]!.title ? phases : [];
  }

  /** The number of the file that an end of a link is in. */
  fileOf(end: number): number {
    return end >= 0 ? this.symbols[end]!.file : -1 - end;
  }

  /** The number of the file that something on the map is, or that it is in. */
  fileAt(hit: Hit | null): number | null {
    if (hit?.type === "symbol") return this.fileOf(hit.i);
    return hit?.type === "file" ? hit.i : null;
  }

  file(path: string): CodeFile | undefined {
    return this.byPath.get(path);
  }

  symbol(node: string | null | undefined): CodeSymbol | undefined {
    return node ? this.byNode.get(node) : undefined;
  }

  flow(id: string | null | undefined): TrailFlow | undefined {
    return id ? this.trail.flows.find((f) => f.id === id) : undefined;
  }

  chapter(id: string): Chapter | undefined {
    return this.trail.chapters.find((c) => c.id === id);
  }

  route(id: string | null): Schemas["TrailRoute"] | undefined {
    return this.trail.routes.find((r) => r.id === id);
  }

  /** The ids of a route's stops. `null` for the whole trail, and for a route that is no longer there. */
  routeStops(id: string | null): string[] | null {
    return this.route(id)?.stops ?? null;
  }

  /** The name of a place in few words: the symbol, else the file. */
  label(p: Place): string {
    return this.symbol(p.node)?.full ?? this.file(p.file)?.tile ?? p.file;
  }

  /** `load/mod.rs:38`, the way a place is written on a button. */
  spot(p: Place, range = false): string {
    const name = this.file(p.file)?.tile ?? p.file;
    if (!p.span) return name;
    return `${name}:${p.span.start}${range && p.span.end > p.span.start ? ` to ${p.span.end}` : ""}`;
  }

  /** `commands/serve.rs:38`: the same with a name that no other file has. */
  exactSpot(p: Place): string {
    const name = this.file(p.file)?.short ?? p.file;
    return p.span ? `${name}:${p.span.start}` : name;
  }
}

/** Where a symbol is defined, as a place to show. */
export function placeOf(cb: Codebase, s: CodeSymbol): Place {
  return { file: cb.files[s.file]!.path, span: { start: s.start, end: s.end }, node: s.id };
}

/** One line of a file as a place, or the whole file when the line is not known. */
export function lineOf(cb: Codebase, file: number, line: number, node?: string): Place {
  return { file: cb.files[file]!.path, span: line > 0 ? { start: line, end: line } : null, ...(node ? { node } : {}) };
}

export const samePlace = (a: Place, b: Place): boolean => a.file === b.file && a.span?.start === b.span?.start && a.span?.end === b.span?.end;
