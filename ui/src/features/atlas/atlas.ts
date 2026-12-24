/** What the map page works out before it shows anything: no state, no drawing. */
import type { CodeFile, Codebase, Place } from "../../lib/atlas/codebase";
import { lineOf, placeOf } from "../../lib/atlas/codebase";
import { ahead, allOf, apply, route, type Between, type Hidden, type Hop, type Shown } from "../../lib/atlas/links";
import { plural, relationVerb } from "../../lib/atlas/labels";
import type { Colouring } from "../../lib/atlas/scene";

/** What the filters leave. */
export const filtered = (cb: Codebase, hidden: Hidden): Shown => (Object.values(hidden).some((g) => g?.size) ? apply(cb, hidden) : allOf(cb));

const COLOURS: Record<Colouring, string> = { category: "Type", level: "Complexity", read: "Lessons", age: "Last change" };
/** What the map can be coloured by. Without git nobody knows what changed when. */
export const coloursOf = (cb: Codebase): { value: Colouring; title: string }[] =>
  (Object.keys(COLOURS) as Colouring[]).filter((c) => c !== "age" || cb.files.some((f) => f.changed !== null)).map((value) => ({ value, title: COLOURS[value] }));

/** How many files a change would touch, in a sentence. */
export function reachText(distance: ReadonlyMap<number, number>): string {
  const n = [0, 0, 0, 0];
  for (const d of distance.values()) n[d]!++;
  return n[1] ? `${plural(n[1], "file uses", "files use")} it directly, ${n[2]! + n[3]!} more within two further steps.` : "No other file uses it, so a change stays here.";
}

/** What the paths from a file lead to, in a sentence. */
export function aheadText(distance: ReadonlyMap<number, number>): string {
  const all = distance.size - 1;
  if (!all) return "It uses no other file, so nothing can be reached from here.";
  const steps = [...distance.values()];
  const one = steps.filter((d) => d === 1).length;
  const two = steps.filter((d) => d === 2).length;
  const further = all - one - two;
  return `You can reach ${plural(all, "file")} from here: ${one} in one step, ${two} in two${further ? `, ${further} further on` : ""}. The dim ones cannot be reached.`;
}

/** The kinds of link with the most of them first. */
export const mostOf = (relations: Record<string, number>): [label: string, n: number][] => Object.entries(relations).sort((a, b) => b[1] - a[1]);

/** "calls ×3, uses a type" */
export const usesText = (relations: Record<string, number>): string =>
  mostOf(relations)
    .slice(0, 2)
    .map(([r, n]) => `${relationVerb(r)}${n > 1 ? ` ×${n}` : ""}`)
    .join(", ");

/** The two ways between two layers as the lines to draw, the thin ones first. */
export function pairOf(a: number, b: number, two: [Between, Between]) {
  return {
    a,
    b,
    on: new Set(two.flatMap((w) => w.pairs.flatMap((p) => [p.x, p.y]))),
    lines: two.flatMap((w, k) => w.pairs.slice(0, 60).map(({ x, y, n }) => ({ x, y, n, back: k === 1 }))).sort((p, q) => p.n - q.n),
  };
}

/** How many links a layer has with each other one, the most first. */
export function layerUses(cb: Codebase, shown: Shown, layer: number): { uses: [layer: number, n: number][]; used: [layer: number, n: number][] } {
  const uses = new Map<number, number>();
  const used = new Map<number, number>();
  const add = (m: Map<number, number>, l: number, n: number) => m.set(l, (m.get(l) ?? 0) + n);
  for (const f of cb.files) {
    for (const [t, { n }] of shown.uses[f.i]!) {
      const to = cb.files[t]!.layer;
      if (f.layer === to) continue;
      if (f.layer === layer) add(uses, to, n);
      else if (to === layer) add(used, f.layer, n);
    }
  }
  const sorted = (m: Map<number, number>) => [...m].sort((a, b) => b[1] - a[1]);
  return { uses: sorted(uses), used: sorted(used) };
}

/** The place in the code for a step of a way: its link, and after the last one what that arrives at. */
export function stepPlace(cb: Codebase, steps: readonly Hop[], at: number): Place {
  const hop = steps[Math.min(at, steps.length - 1)]!;
  if (at < steps.length) return lineOf(cb, cb.fileOf(hop.link.from), hop.link.line);
  const end = hop.in >= 0 ? cb.symbols[hop.in] : undefined;
  return end ? placeOf(cb, end) : { file: cb.files[hop.b]!.path, span: null };
}

/**
 * Two files with a way between them that is worth a look: from where the program
 * starts, through code alone, to a file some steps away that much of the code
 * uses. `null` when no code uses other code.
 */
export function examplePath(cb: Codebase, shown: Shown): [from: number, to: number] | null {
  const FAR = 3;
  const isCode = (f: number) => cb.files[f]!.category === "code";
  const starts = cb.entryPoints.flatMap((i) => cb.symbols[i]?.file ?? []).filter((f) => shown.file[f]);
  const busy = cb.files.filter((f) => shown.file[f.i] && isCode(f.i)).sort((a, b) => shown.uses[b.i]!.size - shown.uses[a.i]!.size);
  let best: [number, number] | null = null;
  let longest = 0;
  for (const from of [...starts, ...busy.slice(0, 5).map((f) => f.i)]) {
    const to = [...ahead(shown, from)]
      .filter(([f, d]) => d > longest && d <= FAR && isCode(f))
      .sort((a, b) => b[1] - a[1] || shown.used[b[0]]!.size - shown.used[a[0]]!.size || a[0] - b[0])
      .slice(0, 20)
      .find(([f]) => route(shown, from, f)!.files.every(isCode));
    if (to) [best, longest] = [[from, to[0]], to[1]];
    if (longest === FAR) break;
  }
  return best;
}

// ---- the files as folders

export interface Folder {
  /** The name, with the folders in it that hold nothing else. */
  name: string;
  path: string;
  folders: Folder[];
  files: CodeFile[];
  /** The number of files in it and below. */
  n: number;
}

/** The files in their folders. A folder that holds only another folder is one with it. */
export function folderOf(files: readonly CodeFile[]): Folder {
  interface Node {
    folders: Map<string, Node>;
    files: CodeFile[];
    n: number;
  }
  const empty = (): Node => ({ folders: new Map(), files: [], n: 0 });
  const root = empty();
  for (const f of files) {
    let at = root;
    at.n++;
    for (const part of f.path.split("/").slice(0, -1)) {
      let next = at.folders.get(part);
      if (!next) at.folders.set(part, (next = empty()));
      next.n++;
      at = next;
    }
    at.files.push(f);
  }
  const close = (node: Node, name: string, path: string): Folder => ({
    name,
    path,
    files: node.files,
    n: node.n,
    folders: [...node.folders]
      .sort((a, b) => a[0].localeCompare(b[0]))
      .map(([part, child]) => {
        let label = part;
        while (child.folders.size === 1 && !child.files.length) {
          const [[inner, next]] = [...child.folders] as [[string, Node]];
          label += `/${inner}`;
          child = next;
        }
        return close(child, label, path ? `${path}/${label}` : label);
      }),
  });
  return close(root, "", "");
}

/** The files whose path holds the text: those whose name starts with it first, then the shorter paths. */
export function matching(files: readonly CodeFile[], text: string, most: number): CodeFile[] {
  const t = text.trim().toLowerCase();
  const starts = (f: CodeFile) => Number(f.name.toLowerCase().startsWith(t));
  return files
    .filter((f) => f.path.toLowerCase().includes(t))
    .sort((a, b) => starts(b) - starts(a) || a.path.length - b.path.length)
    .slice(0, most);
}
