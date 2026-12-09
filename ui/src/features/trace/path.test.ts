import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Card } from "../canvas/model";

// A plain function behind the mock: a spy would count a rejected answer as unhandled.
type Impl = (path: string, q: Record<string, unknown>) => Promise<unknown>;
const get = { impl: (async () => undefined) as Impl, mockReset() { this.impl = async () => undefined; }, mockImplementation(f: Impl) { this.impl = f; } };
vi.mock("../../api/client", () => ({ get: (path: string, q: Record<string, unknown>) => get.impl(path, q) }));

const { PathTool } = await import("./path.svelte");

const card = (id: string, node: string | null, children = 0): Card =>
  ({ id, level: node ? "file" : "module", kind: node ? "file" : "module", label: id, node, summary: null, detail: null, complexity: null, category: null, counts: [], children }) as Card;

const n = (id: string) => ({ id, label: id });
const answer = (nodes: string[], directed: boolean) => {
  get.mockImplementation(async (path: string, q: Record<string, unknown>) => {
    if (path === "/api/trace") {
      expect(q.directed).toBe(directed);
      return { nodes: nodes.map(n), edges: nodes.slice(1).map((t, i) => ({ source: nodes[i], target: t, relation: "calls", confidence: "EXTRACTED", score: 1 })), weakest: 0 };
    }
    if (path === "/api/node") return { node: n(String(q.id)), ancestors: [{ id: "pkg" }, { id: `file:${q.id}` }] };
    return { areas: [{ id: "area:1", members: ["pkg"] }] };
  });
};

describe("PathTool", () => {
  beforeEach(() => get.mockReset());

  it("takes the start, then the end, then starts over", async () => {
    answer(["a", "b"], true);
    const t = new PathTool();
    expect(t.pick(card("c1", "a"))).toBe(true);
    expect(t.from?.id).toBe("a");
    expect(t.next).toBe("to");
    t.pick(card("c2", "b"));
    await vi.waitFor(() => expect(t.route).not.toBeNull());
    expect(t.route!.own).toEqual(["file:a", "file:b"]);
    expect(t.route!.places[0]!.has("area:1")).toBe(true);
    t.pick(card("c3", "c"));
    expect(t.from?.id).toBe("c");
    expect(t.to).toBeNull();
    expect(t.route).toBeNull();
  });

  it("does not pick the start twice, nor a container", () => {
    const t = new PathTool();
    t.pick(card("c1", "a"));
    t.pick(card("c1", "a"));
    expect(t.to).toBeNull();
    // A container opens instead of being picked; a node-less leaf is only explained.
    expect(t.pick(card("m", null, 3))).toBe(false);
    expect(t.hint).toMatch(/not a file or symbol/);
  });

  it("asks again when the direction changes", async () => {
    answer(["a", "b"], true);
    const t = new PathTool();
    t.setEnd("from", { id: "a", label: "a" });
    t.setEnd("to", { id: "b", label: "b" });
    await vi.waitFor(() => expect(t.trace).not.toBeNull());
    answer(["a", "x", "b"], false);
    t.setDirected(false);
    await vi.waitFor(() => expect(t.trace?.nodes).toHaveLength(3));
    t.clear();
    expect(t.trace).toBeNull();
    expect(t.from).toBeNull();
  });

  it("keeps the error when the trace fails", async () => {
    get.mockImplementation(async () => {
      throw new Error("boom");
    });
    const t = new PathTool();
    t.setEnd("from", { id: "a", label: "a" });
    t.setEnd("to", { id: "b", label: "b" });
    await new Promise((r) => setTimeout(r, 20));
    expect(t.error).toBe("boom");
    expect(t.loading).toBe(false);
  });
});
