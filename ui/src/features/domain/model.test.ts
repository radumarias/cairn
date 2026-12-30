import { describe, expect, it } from "vitest";
import ready from "../../../../fixtures/api/getDomains.json";
import { DOMAIN_CARD, crossings, domainsOf, hops, place, stepCounts, type DomainView } from "./model";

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
