import { describe, expect, it } from "vitest";
import type { Trail } from "../../lib/atlas/codebase";
import { sample } from "../../lib/atlas/testing";
import { partingOf } from "../../lib/atlas/diagrams/flow";
import { sourceOf, stepsFor, whoOf } from "./flows";

const withFlows = (keep: (f: Trail["flows"][number]) => boolean, more = 0) =>
  sample("written", (_, t) => {
    t.flows = t.flows.filter(keep);
    for (let i = 0; i < more; i++) t.flows.push({ ...t.flows[0]!, id: `more-${i}` });
  });

describe("flows", () => {
  const cb = sample();
  const answer = cb.flow("answer")!;

  it("says where the flows come from", () => {
    expect(sourceOf(withFlows((f) => f.author === "written"))).toBe("One thing pebble does, told from start to end.");
    expect(sourceOf(withFlows((f) => f.author === "written", 2))).toBe("3 things pebble does, told from start to end.");
    expect(sourceOf(withFlows((f) => f.author === "graph"))).toBe("One flow, read from the calls in the graph. More of them, and the parts they belong to, have to be written.");
    expect(sourceOf(withFlows((f) => f.author === "graph", 1))).toMatch(/^2 flows, read from the calls in the graph\./);
  });

  it("names both ends of a step, and one end of what somebody does alone", () => {
    const step = answer.steps[1]!;
    expect(whoOf(answer, step)).toBe("Server to Store");
    expect(whoOf(answer, { ...step, to: step.from })).toBe("Server");
  });

  it("finds the step at which two ways part", () => {
    expect(partingOf(answer, "found", "missing")).toBe(2);
    expect(partingOf(answer, "found", "found")).toBe(0);
  });

  it("collects the steps of a job from the usual way of every flow", () => {
    expect(stepsFor(cb, "keeping").map((s) => [s.flow.id, s.step.id, s.at])).toEqual([["answer", "back", 2]]);
    expect(stepsFor(cb, "nothing")).toEqual([]);
  });
});
