import { describe, expect, it } from "vitest";
import ready from "../../../../fixtures/api/getDomains.json";
import { DOMAIN_CARD, crossings, domainsOf, place, stepCounts, type DomainView } from "./model";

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
