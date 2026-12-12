import { render } from "@testing-library/svelte";
import { expect, it } from "vitest";
import Host from "./LinkEdge.harness.svelte";
import type { CanvasEdge } from "./model";

const edge = (over: Partial<CanvasEdge>): CanvasEdge => ({
  id: "e",
  source: "a",
  target: "b",
  count: 2,
  confidence: "INFERRED",
  relations: [{ relation: "calls", count: 2, confidence: "INFERRED" }],
  ...over,
});

it("marks a crossing edge in its class and keeps its arrow", () => {
  const { container } = render(Host, { edge: edge({ crossing: true }) });
  expect(container.querySelector(".cairn-edge.crossing")).not.toBeNull();
  expect(container.querySelector(".cairn-edge")!.getAttribute("marker-end")).toBe("url(#cairn-arrow)");
});

it("draws a same_type_as association with no arrow", () => {
  const { container } = render(Host, {
    edge: edge({ association: true, relations: [{ relation: "same_type_as", count: 2, confidence: "INFERRED" }] }),
  });
  expect(container.querySelector(".cairn-edge")!.hasAttribute("marker-end")).toBe(false);
  expect(container.querySelector(".cairn-edge.crossing")).toBeNull();
});
