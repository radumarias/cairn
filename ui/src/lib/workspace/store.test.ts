import { describe, expect, it, vi } from "vitest";
import detail from "../../../../fixtures/api/getNode.json";
import repo from "../../../../fixtures/api/getRepo.json";
import type { Schemas } from "../../api/client";
import { WorkspaceData, type WorkspaceApi } from "./data";
import { Workspace } from "./store.svelte";

type NodeDetail = Schemas["NodeDetail"];

function fakeApi(over: Partial<WorkspaceApi> = {}): WorkspaceApi {
  return {
    repo: vi.fn(async () => repo as Schemas["RepoSummary"]),
    hierarchy: vi.fn(async () => {
      throw new Error("not used");
    }),
    node: vi.fn(async () => detail as NodeDetail),
    ...over,
  };
}

describe("Workspace", () => {
  it("exposes the state through getters and changes it through methods", () => {
    const ws = new Workspace({ view: "map" });
    expect(ws.view).toBe("map");
    ws.setView("trace");
    ws.setPersona("deep");
    ws.setGranularity("symbols");
    ws.toggleCategory("config");
    ws.setTool("path");
    ws.setTab("files");
    expect(ws.snapshot).toMatchObject({
      view: "trace",
      persona: "deep",
      granularity: "symbols",
      hidden: ["config"],
      tool: "path",
      tab: "files",
    });
    ws.showAllCategories();
    expect(ws.hidden).toEqual([]);
    ws.applyLocation({ view: "start", node: "x" });
    expect([ws.view, ws.selection, ws.tab]).toEqual(["start", "x", "info"]);
  });

  it("resolves the breadcrumb for the selection, then walks up it", async () => {
    const api = fakeApi();
    const data = new WorkspaceData(api);
    const ws = new Workspace();
    ws.select("router_router_route");
    await ws.resolveTrail(data);
    expect(ws.trail.map((c) => c.label)).toEqual(["pebble", "server and router", "src", "router.rs", "Router<S>", ".route()"]);
    expect(ws.scope!.label).toBe("router.rs");

    // Nothing to do while the breadcrumb matches the selection.
    await ws.resolveTrail(data);
    expect(api.node).toHaveBeenCalledOnce();

    ws.up();
    expect(ws.selection).toBe("router_router");
    ws.jump(2);
    expect(ws.selection).toBeNull();
    expect(ws.scope!.label).toBe("src");
    await ws.resolveTrail(data);
    expect(ws.trail).toHaveLength(3);
  });

  it("starts the breadcrumb at the repository when nothing is selected", async () => {
    const ws = new Workspace();
    await ws.resolveTrail(new WorkspaceData(fakeApi()));
    expect(ws.trail).toEqual([{ id: "repo", level: "repo", label: "pebble", node: null }]);
  });

  it("drops an answer that arrives after the selection changed", async () => {
    let release!: (d: NodeDetail) => void;
    const api = fakeApi({ node: vi.fn(() => new Promise<NodeDetail>((ok) => (release = ok))) });
    const ws = new Workspace();
    ws.select("router_router_route");
    const pending = ws.resolveTrail(new WorkspaceData(api));
    ws.select(null);
    release(detail as NodeDetail);
    await pending;
    expect(ws.trail).toEqual([]);
  });

  it("gives a node with no place in the hierarchy the repository root, and asks once", async () => {
    const api = fakeApi({ node: vi.fn(async () => ({ ...(detail as NodeDetail), ancestors: [] })) });
    const data = new WorkspaceData(api);
    const ws = new Workspace();
    ws.select("external");
    await ws.resolveTrail(data);
    await ws.resolveTrail(data);
    expect(ws.trail.map((c) => c.id)).toEqual(["repo"]);
    expect(api.node).toHaveBeenCalledOnce();
  });

  it("resolves the breadcrumb again for a new graph", async () => {
    const ws = new Workspace();
    ws.select("router_router_route");
    const first = fakeApi();
    await ws.resolveTrail(new WorkspaceData(first));
    const moved = fakeApi({
      node: vi.fn(async () => {
        const d = structuredClone(detail) as NodeDetail;
        d.ancestors.at(-1)!.label = "renamed()";
        return d;
      }),
    });
    await ws.resolveTrail(new WorkspaceData(moved));
    expect(moved.node).toHaveBeenCalledOnce();
    expect(ws.trail.at(-1)!.label).toBe("renamed()");
  });

  it("drops a breadcrumb from the old graph that answers after the new one", async () => {
    let release!: (d: NodeDetail) => void;
    const old = fakeApi({ node: vi.fn(() => new Promise<NodeDetail>((ok) => (release = ok))) });
    const ws = new Workspace();
    ws.select("router_router_route");
    const slow = ws.resolveTrail(new WorkspaceData(old));
    const renamed = structuredClone(detail) as NodeDetail;
    renamed.ancestors.at(-1)!.label = "new()";
    await ws.resolveTrail(new WorkspaceData(fakeApi({ node: vi.fn(async () => renamed) })));
    release(detail as NodeDetail);
    await slow;
    expect(ws.trail.at(-1)!.label).toBe("new()");
  });

  it("asks again after a failure", async () => {
    let fail = true;
    const api = fakeApi({
      node: vi.fn(async () => {
        if (fail) throw new Error("offline");
        return detail as NodeDetail;
      }),
    });
    const data = new WorkspaceData(api);
    const ws = new Workspace();
    ws.select("router_router_route");
    await expect(ws.resolveTrail(data)).rejects.toThrow("offline");
    fail = false;
    await ws.resolveTrail(data);
    expect(ws.trail).toHaveLength(6);
  });
});

describe("WorkspaceData", () => {
  it("asks once per item and forgets a failure", async () => {
    let n = 0;
    const api = fakeApi({
      hierarchy: vi.fn(async () => {
        n += 1;
        if (n === 1) throw new Error("first fails");
        return { item: { id: "repo" } } as Schemas["HierarchyView"];
      }),
    });
    const data = new WorkspaceData(api);
    await expect(data.hierarchy()).rejects.toThrow();
    await data.hierarchy();
    await data.hierarchy();
    expect(api.hierarchy).toHaveBeenCalledTimes(2);
    await Promise.all([data.repo(), data.repo()]);
    expect(api.repo).toHaveBeenCalledOnce();
  });
});
