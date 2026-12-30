import { describe, expect, it } from "vitest";
import ready from "../../../../fixtures/api/getDomains.json";
import { BADGE, DOMAIN_CARD, badges, crossings, domainsOf, hops, place, stepCounts, type DomainView, type Placed } from "./model";

const view = ready as DomainView;

describe("domain model", () => {
  it("finds where each flow crosses from one domain to the next, once per pair", () => {
    expect(crossings(view)).toEqual([{ from: "domain:requests", to: "domain:storage", flows: ["flow:answer-a-read", "flow:store-a-value"] }]);
    expect(domainsOf(view.flows[0]!)).toEqual(["domain:requests", "domain:storage"]);
    expect(stepCounts(view)).toEqual(
      new Map([
        ["domain:requests", 3],
        ["domain:storage", 2],
      ]),
    );
  });

  it("places the cards left to right along the flows, without overlap", () => {
    const p = place(view);
    const a = p.positions["domain:requests"]!;
    const b = p.positions["domain:storage"]!;
    expect(b.x).toBeGreaterThanOrEqual(a.x + DOMAIN_CARD.width);
    expect(p.width).toBeGreaterThanOrEqual(b.x + DOMAIN_CARD.width);
    expect(p.edges).toHaveLength(1);
    expect(p.edges[0]!.path).toMatch(new RegExp(`^M${a.x + DOMAIN_CARD.width},`));
  });

  it("keeps domains no flow reaches, and draws no edge to a domain that is not there", () => {
    const lone: DomainView = {
      ...view,
      domains: [...view.domains, { id: "domain:x", name: "X", summary: { text: "x", source: "agent" }, entities: ["n"] }],
      flows: [...view.flows, { id: "flow:y", name: "Y", steps: [view.flows[0]!.steps[0]!, { text: "t", within: "domain:gone", cites: ["n"] }] }],
    };
    const p = place(lone);
    expect(Object.keys(p.positions)).toHaveLength(3);
    expect(p.edges.every((e) => e.to !== "domain:gone")).toBe(true);
    const boxes = Object.values(p.positions);
    for (const [i, r] of boxes.entries())
      for (const s of boxes.slice(i + 1)) {
        const apart = r.x + DOMAIN_CARD.width <= s.x || s.x + DOMAIN_CARD.width <= r.x || r.y + DOMAIN_CARD.height <= s.y || s.y + DOMAIN_CARD.height <= r.y;
        expect(apart).toBe(true);
      }
  });
});

describe("domain layout on a narrow stage", () => {
  it("wraps the cards into rows when a row fits the stage better than a line", () => {
    const four: DomainView = {
      ...view,
      domains: ["a", "b", "c", "d"].map((k) => ({ id: `domain:${k}`, name: k, summary: { text: k, source: "agent" as const }, entities: ["n"] })),
      flows: [{ id: "flow:f", name: "F", steps: ["a", "b", "c", "d"].map((k) => ({ text: k, within: `domain:${k}`, cites: ["n"] })) }],
    };
    const wide = place(four, { width: 2000, height: 600 });
    expect(new Set(Object.values(wide.positions).map((p) => p.y)).size).toBe(1);
    const narrow = place(four, { width: 700, height: 600 });
    expect(new Set(Object.values(narrow.positions).map((p) => p.y)).size).toBe(2);
    expect(narrow.width).toBeLessThanOrEqual(700);
    expect(narrow.edges).toHaveLength(3);
  });
});

describe("a flow's moves between domains", () => {
  const steps = (ks: string[]) => ks.map((k) => ({ text: k, within: `domain:${k}`, cites: ["n"] }));
  it("lists each move with the step that lands in the next domain", () => {
    const f = { id: "flow:f", name: "F", steps: steps(["a", "a", "b", "a"]) };
    expect(hops(f)).toEqual([
      { from: "domain:a", to: "domain:b", step: 2 },
      { from: "domain:b", to: "domain:a", step: 3 },
    ]);
  });

  it("draws a pair crossed both ways as two curves, not one over the other", () => {
    const two: DomainView = {
      ...view,
      domains: ["a", "b"].map((k) => ({ id: `domain:${k}`, name: k, summary: { text: k, source: "agent" as const }, entities: ["n"] })),
      flows: [{ id: "flow:f", name: "F", steps: steps(["a", "b", "a"]) }],
    };
    const [there, back] = place(two).edges;
    expect(there!.mid.y).not.toBe(back!.mid.y);
  });
});

describe("the numbers of a flow's moves on the map", () => {
  const steps = (ks: string[]) => ks.map((k) => ({ text: k, within: `domain:${k}`, cites: ["n"] }));
  const flowOf = (ks: string[]): DomainView => ({
    ...view,
    domains: [...new Set(ks)].map((k) => ({ id: `domain:${k}`, name: k, summary: { text: k, source: "agent" as const }, entities: ["n"] })),
    flows: [{ id: "flow:f", name: "F", steps: steps(ks) }],
  });
  const apart = (at: { x: number; y: number }[]) => {
    for (const [i, a] of at.entries()) for (const b of at.slice(i + 1)) expect(Math.hypot(a.x - b.x, a.y - b.y)).toBeGreaterThanOrEqual(BADGE * 2);
  };
  const clear = (at: { x: number; y: number }[], p: Placed) => {
    for (const { x, y } of at)
      for (const c of Object.values(p.positions)) {
        const off = Math.hypot(Math.max(c.x - x, 0, x - c.x - DOMAIN_CARD.width), Math.max(c.y - y, 0, y - c.y - DOMAIN_CARD.height));
        expect(off).toBeGreaterThanOrEqual(BADGE);
      }
  };
  const stages = { wide: undefined, tall: { width: 320, height: 1200 }, square: { width: 640, height: 600 } };

  it.each(Object.entries(stages))("keeps them apart and off the cards on a %s stage", (_, stage) => {
    for (const ks of [["a", "b"], ["a", "b", "a", "b", "a"], ["a", "b", "c", "a"], ["a", "b", "c", "d", "a", "c", "b", "d"]]) {
      const v = flowOf(ks);
      const p = place(v, stage);
      const at = badges(p, hops(v.flows[0]!));
      expect(at.map((b) => b.step)).toEqual(hops(v.flows[0]!).map((h) => h.step));
      apart(at);
      clear(at, p);
    }
  });

  it("puts a single move's number in the middle of its curve", () => {
    const v = flowOf(["a", "b"]);
    const p = place(v);
    expect(badges(p, hops(v.flows[0]!))).toEqual([{ from: "domain:a", to: "domain:b", step: 1, ...p.edges[0]!.mid }]);
  });

  it("leaves out a move whose domain has no card", () => {
    const v = flowOf(["a", "b"]);
    expect(badges({ ...place(v), edges: [] }, hops(v.flows[0]!))).toEqual([]);
  });
});
