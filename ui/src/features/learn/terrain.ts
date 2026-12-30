/** The hill behind the trail: a smooth height field, cut into contour lines with marching squares. */
type Point = readonly [x: number, y: number];

const bump = (x: number, y: number, cx: number, cy: number, r: number, h: number) => h * Math.exp(-((x - cx) ** 2 + (y - cy) ** 2) / (r * r));
const heightAt = (x: number, y: number) =>
  bump(x, y, 0.84, 0.16, 0.34, 1) +
  bump(x, y, 0.5, 0.58, 0.24, 0.34) +
  bump(x, y, 0.16, 0.2, 0.22, 0.42) +
  bump(x, y, 1.05, 0.95, 0.3, 0.3) +
  0.045 * Math.sin(9 * x + 3 * y) * Math.cos(7 * y - 4 * x) +
  0.02 * Math.sin(21 * x - 11 * y);

type Side = "top" | "right" | "bottom" | "left";
/** Which sides of a cell a line joins, by which of its corners are higher: 1 the upper left, then clockwise 2, 4 and 8. */
const JOINS: Partial<Record<number, [Side, Side][]>> = {
  1: [["left", "top"]],
  2: [["top", "right"]],
  3: [["left", "right"]],
  4: [["right", "bottom"]],
  5: [["left", "bottom"], ["top", "right"]],
  6: [["top", "bottom"]],
  7: [["left", "bottom"]],
  8: [["bottom", "left"]],
  9: [["top", "bottom"]],
  10: [["top", "left"], ["bottom", "right"]],
  11: [["right", "bottom"]],
  12: [["left", "right"]],
  13: [["top", "right"]],
  14: [["left", "top"]],
};

const COLUMNS = 72;
const key = ([x, y]: Point) => `${x.toFixed(3)},${y.toFixed(3)}`;

/** Joins pieces that share an end into long lines. */
function joined(pieces: [Point, Point][]): Point[][] {
  const ends = new Map<string, number[]>();
  pieces.forEach((piece, i) =>
    piece.forEach((p) => {
      const at = ends.get(key(p));
      if (at) at.push(i);
      else ends.set(key(p), [i]);
    }),
  );
  const used = new Set<number>();
  return pieces.flatMap((piece, i) => {
    if (used.has(i)) return [];
    used.add(i);
    const line: Point[] = [...piece];
    for (const forward of [true, false]) {
      for (;;) {
        const end = forward ? line.at(-1)! : line[0]!;
        const next = ends.get(key(end))?.find((q) => !used.has(q));
        if (next === undefined) break;
        used.add(next);
        const [a, b] = pieces[next]!;
        const on = key(a) === key(end) ? b : a;
        if (forward) line.push(on);
        else line.unshift(on);
      }
    }
    return [line];
  });
}

export interface Contour {
  d: string;
  /** Drawn a little stronger, like every fourth line of a map. */
  major: boolean;
}

export function contours(w: number, h: number, step = 0.075): Contour[] {
  const rows = Math.max(20, Math.round((COLUMNS * h) / w));
  const field = Array.from({ length: rows + 1 }, (_, j) => Array.from({ length: COLUMNS + 1 }, (_, i) => heightAt(i / COLUMNS, j / rows)));
  const out: Contour[] = [];
  let n = 0;
  for (let level = step; level < 1.3; level += step, n++) {
    const pieces: [Point, Point][] = [];
    const cut = (p: number, q: number) => (level - p) / (q - p);
    for (let j = 0; j < rows; j++) {
      for (let i = 0; i < COLUMNS; i++) {
        const a = field[j]![i]!;
        const b = field[j]![i + 1]!;
        const c = field[j + 1]![i + 1]!;
        const d = field[j + 1]![i]!;
        const joins = JOINS[Number(a > level) | (Number(b > level) << 1) | (Number(c > level) << 2) | (Number(d > level) << 3)];
        if (!joins) continue;
        const side: Record<Side, Point> = { top: [i + cut(a, b), j], right: [i + 1, j + cut(b, c)], bottom: [i + cut(d, c), j + 1], left: [i, j + cut(a, d)] };
        for (const [from, to] of joins) pieces.push([side[from], side[to]]);
      }
    }
    let d = "";
    const at = ([x, y]: Point) => `${x.toFixed(1)} ${y.toFixed(1)}`;
    for (const line of joined(pieces)) {
      if (line.length < 6) continue;
      const p = line.map(([x, y]): Point => [(x / COLUMNS) * w, (y / rows) * h]);
      d += `M${at(p[0]!)}`;
      for (let k = 1; k < p.length - 1; k++) d += `Q${at(p[k]!)} ${at([(p[k]![0] + p[k + 1]![0]) / 2, (p[k]![1] + p[k + 1]![1]) / 2])}`;
    }
    if (d) out.push({ d, major: n % 4 === 3 });
  }
  return out;
}

/** The path up the hill, drawn through these points of the picture. */
const PATH: Point[] = [[-0.04, 0.98], [0.1, 0.8], [0.26, 0.62], [0.4, 0.74], [0.54, 0.52], [0.68, 0.6], [0.78, 0.36], [0.875, 0.2]];
/** Where the first chapter stands, as a part of the way. */
const FIRST = 0.13;

export class Way {
  readonly #points: Point[] = [];
  /** The length of the way up to each point. */
  readonly #length: number[] = [0];
  readonly #all: number;
  /** Where each chapter stands, as a part of the way. */
  readonly marks: number[];

  constructor(w: number, h: number, chapters: number) {
    const k = PATH.map(([x, y]): Point => [x * w, y * h]);
    for (let i = 0; i < k.length - 1; i++) {
      const [a, b, c, d] = [k[Math.max(0, i - 1)]!, k[i]!, k[i + 1]!, k[Math.min(k.length - 1, i + 2)]!];
      const curve = (n: 0 | 1, t: number) => 0.5 * (2 * b[n] + (c[n] - a[n]) * t + (2 * a[n] - 5 * b[n] + 4 * c[n] - d[n]) * t * t + (3 * b[n] - a[n] - 3 * c[n] + d[n]) * t ** 3);
      for (let t = 0; t < 1; t += 0.04) this.#points.push([curve(0, t), curve(1, t)]);
    }
    this.#points.push(k.at(-1)!);
    for (let i = 1; i < this.#points.length; i++) {
      const [x0, y0] = this.#points[i - 1]!;
      const [x1, y1] = this.#points[i]!;
      this.#length.push(this.#length[i - 1]! + Math.hypot(x1 - x0, y1 - y0));
    }
    this.#all = this.#length.at(-1)!;
    this.marks = Array.from({ length: chapters }, (_, i) => (chapters > 1 ? FIRST + ((1 - FIRST) * i) / (chapters - 1) : 1));
  }

  /** The point after a part of the way. */
  at(part: number): Point {
    const i = this.#length.findIndex((l) => l >= part * this.#all - 1e-6);
    return this.#points[Math.max(0, i)]!;
  }

  /** The way from its beginning up to a part of it. */
  d(part: number): string {
    return "M" + this.#points.filter((_, i) => this.#length[i]! <= part * this.#all + 0.1).map(([x, y]) => `${x.toFixed(1)} ${y.toFixed(1)}`).join("L");
  }

  /** How far it was walked: chapter by chapter, up to the first that is not finished. */
  walked(chapters: readonly { done: number; total: number }[]): number {
    let far = 0;
    for (const [i, c] of chapters.entries()) {
      const from = i ? this.marks[i - 1]! : 0;
      far = from + (this.marks[i]! - from) * (c.total ? c.done / c.total : 0);
      if (c.done < c.total) break;
    }
    return far;
  }
}
