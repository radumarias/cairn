/** Which packages or folders the boxes of the big picture hold, worked out from the files. */
import type { Category } from "../labels";

export interface Held {
  /** The name of the folder, with the one above it where another has the same. */
  name: string;
  path: string;
  /** How many files of code it has. */
  files: number;
}

/** What makes its folder a package. */
const MANIFESTS = new Set(["Cargo.toml", "package.json", "pyproject.toml", "setup.py", "go.mod", "pom.xml", "build.gradle", "build.gradle.kts", "composer.json", "mix.exs"]);

const folderOf = (path: string) => path.slice(0, path.lastIndexOf("/") + 1);
const lastOf = (path: string) => path.replace(/\/$/, "").split("/").at(-1)!;

/** The folder that all `paths` are in. */
function baseOf(paths: readonly string[]): string {
  let base = folderOf(paths[0]!);
  for (const path of paths) while (!path.startsWith(base)) base = folderOf(base.slice(0, -1));
  return base;
}

/** The nearest package around each file. */
function packages(files: readonly { path: string }[]): (path: string) => string {
  const dirs = new Set(files.filter((f) => MANIFESTS.has(lastOf(f.path))).map((f) => folderOf(f.path)));
  const known = new Map<string, string>();
  const of = (dir: string): string => {
    let found = known.get(dir);
    if (found === undefined) {
      found = !dir || dirs.has(dir) ? dir : of(folderOf(dir.slice(0, -1)));
      known.set(dir, found);
    }
    return found;
  };
  return (path) => of(folderOf(path));
}

/** The files by the folder that `of` gives, the largest folder first. */
function gather(paths: readonly string[], of: (path: string) => string): Held[] {
  const count = new Map<string, number>();
  for (const path of paths) count.set(of(path), (count.get(of(path)) ?? 0) + 1);
  const held = [...count].map(([path, files]) => ({ name: lastOf(path), path, files }));
  const names = new Map<string, number>();
  for (const { name } of held) names.set(name, (names.get(name) ?? 0) + 1);
  for (const h of held) if (names.get(h.name)! > 1) h.name = h.path.replace(/\/$/, "").split("/").slice(-2).join("/");
  return held.sort((a, b) => b.files - a.files || a.path.localeCompare(b.path));
}

/** The packages in one box, or, when it is about a single one, the folders in that, or its files. */
function inside(paths: readonly string[], packageOf: (path: string) => string): Held[] {
  if (!paths.length) return [];
  const held = gather(paths, packageOf).filter((h) => h.path);
  if (held.length > 1) return held;
  const base = baseOf(paths);
  const below = (path: string) => base + path.slice(base.length).split("/")[0]! + "/";
  const folders = paths.filter((p) => p.indexOf("/", base.length) >= 0);
  const found = gather(folders, below);
  if (found.length > 1) return found;
  const loose = paths.filter((p) => p.indexOf("/", base.length) < 0);
  return [...found, ...loose.map((path) => ({ name: lastOf(path).replace(/(?<=.)\.[^.]*$/, ""), path, files: 1 }))];
}

/** What each box holds. A file is in the box with the longest path that its name starts with. */
export function heldBy(files: readonly { path: string; category: Category }[], boxes: readonly { id: string; paths: readonly string[] }[]): Map<string, Held[]> {
  const starts = boxes.flatMap((b) => b.paths.map((path) => ({ id: b.id, path }))).sort((a, b) => b.path.length - a.path.length);
  const mine = new Map<string, string[]>(boxes.map((b) => [b.id, []]));
  for (const { path, category } of files) {
    if (category !== "code" && category !== "data") continue;
    const start = starts.find((s) => path.startsWith(s.path));
    if (start) mine.get(start.id)!.push(path);
  }
  const packageOf = packages(files);
  return new Map([...mine].map(([id, paths]) => [id, inside(paths, packageOf)]));
}

/** The width of a name in the drawing, with what is around it, and the space after it. */
const widthOf = (name: string) => name.length * 6.8 + 14;
const SPACE = 4;

/** As many names as fit into `most` lines of this width, and how many there are beside them. */
export function fitHeld(held: readonly Held[], width: number, most: number): { shown: Held[]; more: number; lines: number } {
  const more = widthOf("+999");
  const shown: Held[] = [];
  let line = 1;
  let x = 0;
  for (const [i, h] of held.entries()) {
    const w = Math.min(width, widthOf(h.name));
    if (x && x + w > width) {
      line++;
      x = 0;
    }
    // The last line keeps room for the number of those that are not shown.
    const room = line === most && i < held.length - 1 ? width - more - SPACE : width;
    if (line > most || (x && x + w > room)) {
      line = Math.min(line, most);
      break;
    }
    shown.push(h);
    x += w + SPACE;
  }
  return { shown, more: held.length - shown.length, lines: held.length ? line : 0 };
}
