import { describe, expect, it } from "vitest";
import { sample } from "../testing";
import { HEAD, layoutFlow, phaseOf, stepsOf } from "./flow";
import { besides } from "./near";
import { arrowBetween, stopOfBox } from "./picture";
import { scrollFor } from "./scroll";
import { placeStack, planStack, wireStack, wrapStack } from "./stack";

const stack = (parts: string, uses: string) => ({
  parts: parts.split(" ").map((id) => ({ id, title: id, summary: "", paths: [], words: [] })),
  uses: uses.split(" ").map((u) => ({ from: u.split(">")[0]!, to: u.split(">")[1]! })),
});

describe("a stack", () => {
  const plan = planStack(stack("core graph store cli", "cli>graph cli>store cli>core graph>core store>graph store>core"));

  it("puts a part under everything that uses it", () => {
    expect(plan.rows).toEqual([["cli"], ["store"], ["graph"], ["core"]]);
  });

  it("draws no arrow that follows from others, and still knows every use", () => {
    expect(plan.edges).toEqual(expect.arrayContaining([["cli", "store"], ["store", "graph"], ["graph", "core"]]));
    expect(plan.edges).toHaveLength(3);
    expect(plan.uses.get("cli")).toEqual(["graph", "store", "core"]);
    expect(plan.users.get("core")).toEqual(["cli", "graph", "store"]);
  });

  it("survives a circle and a part that nobody declared", () => {
    const p = planStack(stack("a b", "a>b b>a a>gone"));
    expect(p.rows.flat().sort()).toEqual(["a", "b"]);
    expect(p.uses.get("a")).toEqual(["b"]);
  });

  it("draws an arrow to each part of a circle, since none of them follows from the others", () => {
    const edges = (parts: string, uses: string) => planStack(stack(parts, uses)).edges.map((e) => e.join(">")).sort();
    // Everything after the first use of `cli` goes around: a, b, c and a again.
    expect(edges("cli a b c", "cli>a cli>b a>b b>c c>a")).toEqual(["a>b", "b>c", "c>a", "cli>a", "cli>b"]);
    // What `b` leads to only by way of `a` does not follow for `a`.
    expect(edges("a b c low", "a>b b>c c>a a>low")).toEqual(["a>b", "a>low", "b>c", "c>a"]);
  });

  it("keeps the boxes of a row apart and leads an arrow around the boxes between", () => {
    // `top` uses `low` directly, past a full row.
    const p = planStack(stack("top a b c low side", "top>a top>b top>c a>side b>side c>side top>low side>low"));
    const l = placeStack(p, 700, 500);
    for (const row of p.rows) {
      const xs = row.map((id) => l.at.get(id)!.x).sort((x, y) => x - y);
      xs.slice(1).forEach((x, i) => expect(x - xs[i]!).toBeGreaterThanOrEqual(l.w));
      expect(xs[0]).toBeGreaterThanOrEqual(0);
      expect(xs.at(-1)! + l.w).toBeLessThanOrEqual(700);
    }
    for (const wire of wireStack(p, l)) {
      expect(wire.d).toMatch(/^M[\d. ]+C/);
      expect(wire.d).not.toContain("NaN");
      expect(wire.y).toBeCloseTo(l.at.get(wire.to)!.y - 3);
    }
  });
});

describe("a stack of many parts", () => {
  const names = Array.from({ length: 14 }, (_, i) => `m${i}`);
  const wide = planStack(stack(`app ${names.join(" ")} core`, names.flatMap((n) => [`app>${n}`, `${n}>core`]).join(" ")));

  it("breaks a row that is too long, and keeps the parts under those that use them", () => {
    expect(wide.rows.map((r) => r.length)).toEqual([1, 14, 1]);
    const p = wrapStack(wide, 700);
    expect(p.rows.length).toBeGreaterThan(3);
    expect(p.rows.flat().sort()).toEqual(wide.rows.flat().sort());
    expect([p.rows[0], p.rows.at(-1)]).toEqual([["app"], ["core"]]);
    const l = placeStack(p, 700, 500);
    // Wide enough to say what a part does.
    expect(l.w).toBeGreaterThan(120);
    for (const wire of wireStack(p, l)) expect(wire.d).not.toContain("NaN");
  });

  it("keeps every arrow on the drawing, between the boxes of the rows it passes", () => {
    const l = placeStack(wrapStack(wide, 700), 700, 500);
    for (const wire of wireStack(wrapStack(wide, 700), l)) {
      const xs = [...wire.d.matchAll(/(-?[\d.]+) -?[\d.]+/g)].map((m) => Number(m[1]));
      expect(Math.min(...xs)).toBeGreaterThan(0);
      expect(Math.max(...xs)).toBeLessThan(700);
    }
  });

  it("draws an arrow that goes up from the top of its box to the bottom of the box it uses", () => {
    const at = new Map([
      ["a", { x: 100, y: 0 }],
      ["b", { x: 100, y: 100 }],
      ["c", { x: 100, y: 200 }],
    ]);
    const p = { rows: [["a"], ["b"], ["c"]], edges: [["c", "a"]] as [string, string][], uses: new Map(), users: new Map() };
    const [wire] = wireStack(p, { at, w: 124, h: 72, width: 400, height: 300 });
    expect(wire).toMatchObject({ from: "c", to: "a", up: true, y: 75 });
    expect(wire!.d.startsWith(`M${wire!.x} 75`)).toBe(true);
    // It passes b beside the box, not behind it, and ends at the top of c.
    expect(wire!.d).toMatch(/L(86|238) 176/);
    expect(wire!.d).toMatch(/ 200$/);
  });

  it("evens out what it breaks, and leaves alone what fits", () => {
    const lengths = wrapStack(wide, 700).rows.slice(1, -1).map((r) => r.length);
    expect(Math.max(...lengths) - Math.min(...lengths)).toBeLessThanOrEqual(1);
    expect(wrapStack(wide, 4000)).toBe(wide);
    // Before the drawing has a size, and on the narrowest screen.
    for (const w of [0, 60]) expect(wrapStack(wide, w).rows.flat()).toHaveLength(16);
  });
});

describe("a flow", () => {
  const cb = sample();
  const flow = cb.flow("answer")!;

  it("follows a way, and the usual one when the way is not known", () => {
    expect(stepsOf(flow, undefined).map((s) => s.id)).toEqual(flow.ways[0]!.steps);
    expect(stepsOf(flow, "gone").map((s) => s.id)).toEqual(flow.ways[0]!.steps);
    const other = flow.ways[1]!;
    expect(stepsOf(flow, other.id).map((s) => s.id)).toEqual(other.steps);
  });

  it("gives every step a row, and every stretch of the story a band around its rows", () => {
    const steps = stepsOf(flow, undefined);
    const l = layoutFlow(flow, steps, 800, 600);
    expect(l.rows.map((r) => r.step)).toEqual(steps);
    expect(l.rows[0]!.y).toBeGreaterThanOrEqual(HEAD);
    l.rows.slice(1).forEach((r, i) => expect(r.y - l.rows[i]!.y).toBeGreaterThanOrEqual(l.row));
    for (const b of l.bands) {
      expect(l.rows[b.first]!.y).toBeGreaterThan(b.top);
      expect(l.rows[b.last]!.y + l.row).toBeLessThanOrEqual(b.top + b.height + 4);
      expect(phaseOf(flow, l.rows[b.first]!.step.id)!.title).toBe(b.title);
    }
  });

  it("scrolls rather than squeezing the actors", () => {
    expect(layoutFlow(flow, flow.steps, 100, 300).width).toBe(3 * 74);
    expect(layoutFlow(flow, flow.steps, 900, 300)).toMatchObject({ width: 900, column: 300 });
  });
});

it("besides counts the links to each other file, the most first", () => {
  const cb = sample();
  const route = cb.symbol("router_router_route")!;
  const [store] = besides(cb, cb.from[route.i]!, "to", route.file);
  expect(store).toMatchObject({ file: { path: "src/store.rs" }, n: 2 });
  expect(store!.relations).toEqual({ Calls: 2 });
  expect(besides(cb, cb.from[route.i]!, "to", store!.file.i)).toEqual([]);
});

it("a box leads to the stop it opens, else to the first that tells it beside others", () => {
  const stops = [{ boxes: ["*"] }, { boxes: ["web", "mail"] }, { boxes: ["store"] }, { boxes: ["mail"] }];
  expect(stopOfBox(stops, "store")).toBe(2);
  expect(stopOfBox(stops, "mail")).toBe(3);
  expect(stopOfBox(stops.slice(0, 3), "mail")).toBe(1);
  expect(stopOfBox(stops, "nobody")).toBe(-1);
});

describe("arrows of the big picture", () => {
  const grid = { left: 0, unit: 100, row: 60, gap: 12, y: (r: number) => r * 72 };
  const box = (row: number, column: number, width = 1.5) => ({ row, column, width });

  it("go straight down between boxes that stand over each other", () => {
    expect(arrowBetween(box(0, 0, 6), box(1, 1.5), grid)).toEqual({ d: "M225 60V70", tip: "M220 64l5 6 5-6" });
  });

  it("bend from their own box to the other, and touch no third one", () => {
    // From the first of four to the third of four in the row below.
    expect(arrowBetween(box(0, 0), box(1, 3), grid).d).toBe("M112.5 60V66H337.5V70");
    expect(arrowBetween(box(0, 3), box(1, 0), grid).d).toBe("M337.5 60V66H112.5V70");
  });

  it("go up to a box above, and round to one in the same row", () => {
    expect(arrowBetween(box(1, 0), box(0, 0), grid)).toEqual({ d: "M75 72V62", tip: "M70 68l5-6 5 6" });
    expect(arrowBetween(box(0, 0), box(0, 1.5), grid)).toEqual({ d: "M112.5 60V66H187.5V62", tip: "M182.5 68l5-6 5 6" });
  });
});

describe("scrolling to a box", () => {
  it("leaves alone what is in view and centres what is not", () => {
    expect(scrollFor({ scrollTop: 0, clientHeight: 400 }, 100, 172)).toBeNull();
    expect(scrollFor({ scrollTop: 0, clientHeight: 400 }, 500, 572)).toBe(336);
    expect(scrollFor({ scrollTop: 300, clientHeight: 400 }, 20, 92)).toBe(0);
  });
});
