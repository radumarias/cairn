import { describe, expect, it } from "vitest";
import { aimAt, between, hitAt, wholeMap, zoomed } from "./camera";
import { layoutKey, layoutOf, type Rect } from "./layout";
import { allOf, apply } from "./links";
import { blocksOf } from "./scene";
import { sample } from "./testing";

const cb = sample();
const stage = { w: 900, h: 600 };
const inside = (a: Rect, b: Rect) => a.x >= b.x && a.y >= b.y && a.x + a.w <= b.x + b.w + 0.01 && a.y + a.h <= b.y + b.h + 0.01;
const apart = (a: Rect, b: Rect) => a.x + a.w <= b.x + 0.01 || b.x + b.w <= a.x + 0.01 || a.y + a.h <= b.y + 0.01 || b.y + b.h <= a.y + 0.01;

describe.each([false, true])("the map, symbols shown: %s", (symbols) => {
  const l = layoutOf(cb, symbols, stage);

  it("puts every file in its layer, and no two on one place", () => {
    const tiles = cb.files.map((f) => l.file[f.i]!);
    cb.files.forEach((f, i) => expect(inside(tiles[i]!, l.layer[f.layer]!)).toBe(true));
    for (let i = 0; i < tiles.length; i++) for (let j = 0; j < i; j++) expect(apart(tiles[i]!, tiles[j]!)).toBe(true);
    const layers = cb.layers.map((x) => l.layer[x.i]!);
    for (let i = 0; i < layers.length; i++) for (let j = 0; j < i; j++) expect(apart(layers[i]!, layers[j]!)).toBe(true);
  });

  it("puts the symbols in their file when they are shown", () => {
    if (symbols) for (const s of cb.symbols) expect(inside(l.symbol[s.i]!, l.file[s.file]!)).toBe(true);
    else expect(cb.symbols.every((s) => l.symbol[s.i] === undefined)).toBe(true);
  });
});

it("a layout is kept for as long as the window has about the same shape", () => {
  expect(layoutOf(cb, false, stage)).toBe(layoutOf(cb, false, { w: 910, h: 605 }));
  expect(layoutKey(false, stage)).not.toBe(layoutKey(false, { w: 390, h: 400 }));
  expect(layoutKey(false, stage)).not.toBe(layoutKey(true, stage));
});

describe("symbols from far away", () => {
  const cell = (n: number): Rect => ({ x: 10 + (n % 4) * 20, y: 100 + Math.floor(n / 4) * 19, w: 18, h: 17 });

  it("become one block and its last row", () => {
    expect(blocksOf(Array.from({ length: 10 }, (_, n) => cell(n)))).toEqual([
      { x: 10, y: 100, w: 78, h: 38 },
      { x: 10, y: 138, w: 38, h: 19 },
    ]);
  });

  it("leave a gap where one is hidden", () => {
    expect(blocksOf([cell(0), cell(1), cell(3)])).toEqual([
      { x: 10, y: 100, w: 38, h: 19 },
      { x: 70, y: 100, w: 18, h: 19 },
    ]);
    expect(blocksOf([])).toEqual([]);
  });
});

describe("the camera", () => {
  const l = layoutOf(cb, true, stage);
  const seen = (c: { s: number; x: number; y: number }, r: Rect) => ({ x: (r.x - c.x) * c.s, y: (r.y - c.y) * c.s, w: r.w * c.s, h: r.h * c.s });

  it("shows the whole map, or what it is aimed at, inside the stage", () => {
    const all = { x: 0, y: 0, ...stage };
    expect(inside(seen(wholeMap(l, stage), { x: 0, y: 0, w: l.w, h: l.h }), all)).toBe(true);
    const files = [3, 5];
    for (const i of files) expect(inside(seen(aimAt(l, stage, { files }), l.file[i]!), all)).toBe(true);
    expect(aimAt(l, stage, null)).toEqual(wholeMap(l, stage));
    // A file that is not on the map does not move the view anywhere odd.
    expect(aimAt(l, stage, { files: [999] })).toEqual(wholeMap(l, stage));
  });

  it("zooms around the pointer, within limits", () => {
    const c = wholeMap(l, stage);
    const z = zoomed(l, stage, c, 1.2, 300, 200);
    expect(z.x + 300 / z.s).toBeCloseTo(c.x + 300 / c.s);
    expect(z.y + 200 / z.s).toBeCloseTo(c.y + 200 / c.s);
    expect(zoomed(l, stage, c, 1000).s).toBe(2.4);
    expect(zoomed(l, stage, c, 1e-6).s).toBeGreaterThan(0);
  });

  it("travels from one view to the other", () => {
    const a = wholeMap(l, stage);
    const b = aimAt(l, stage, { files: [6] });
    for (const [t, c] of [[0, a], [1, b]] as const) {
      const at = between(a, b, stage, t);
      for (const k of ["s", "x", "y"] as const) expect(at[k]).toBeCloseTo(c[k]);
    }
  });

  it("knows what is under the pointer", () => {
    const c = aimAt(l, stage, { files: [5] });
    const get = cb.symbol("store_memorystore_get")!;
    const middle = (r: Rect) => [(r.x + r.w / 2 - c.x) * c.s, (r.y + r.h / 2 - c.y) * c.s] as const;
    expect(hitAt(cb, l, c, ...middle(l.symbol[get.i]!), allOf(cb), true, false)).toEqual({ type: "symbol", i: get.i });
    expect(hitAt(cb, l, c, ...middle(l.symbol[get.i]!), allOf(cb), false, false)).toEqual({ type: "file", i: 5 });
    // A hidden file is no answer, unless an answer is being looked for.
    const none = apply(cb, { category: new Set(["code"]) });
    expect(hitAt(cb, l, c, ...middle(l.file[5]!), none, true, false)).toBeNull();
    expect(hitAt(cb, l, c, ...middle(l.file[5]!), none, false, true)).toEqual({ type: "file", i: 5 });
    expect(hitAt(cb, l, c, -9999, -9999, allOf(cb), true, false)).toBeNull();
  });
});
