import { describe, expect, it } from "vitest";
import { sample } from "../testing";
import { HEAD, layoutFlow, phaseOf, stepsOf } from "./flow";
import { besides } from "./near";
import { placeStack, planStack, wireStack } from "./stack";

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
