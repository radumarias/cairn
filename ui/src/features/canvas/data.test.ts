import { describe, expect, it } from "vitest";
import { CanvasData, Limiter, type CanvasApi } from "./data";
import { fixtureApi } from "./testing";

describe("CanvasData", () => {
  it("opens the top as the areas; an area of several parts holds them, with the links between them", async () => {
    const api = fixtureApi();
    const lv = await new CanvasData(api).level(null);
    expect(lv.key).toBe("repo");
    expect(lv.noun).toBe("areas");
    expect(lv.items.map((i) => i.card.id)).toEqual(["area:serving", "area:storage"]);
    const serving = lv.items[0]!;
    expect(serving.card).toMatchObject({ kind: "area", label: "server and router", children: 4 });
    expect(serving.inner!.cards.map((c) => c.label)).toEqual(["lib.rs", "main.rs", "router.rs", "server.rs"]);
    // Links between members come from their parent's view, and only between members.
    expect(serving.inner!.links.length).toBeGreaterThan(0);
    for (const l of serving.inner!.links) {
      expect(serving.inner!.cards.map((c) => c.id)).toContain(l.source);
      expect(serving.inner!.cards.map((c) => c.id)).toContain(l.target);
    }
    expect(lv.links).toHaveLength(2);
  });

  it("opens an area as its members, each holding its children", async () => {
    const lv = await new CanvasData(fixtureApi()).level({ id: "area:serving", level: "area", label: "server and router", node: null });
    expect(lv.items.map((i) => i.card.id)).toEqual(["file:src/lib.rs", "file:src/main.rs", "file:src/router.rs", "file:src/server.rs"]);
    // Files hold their symbols only at symbol granularity.
    expect(lv.items.every((i) => !i.inner)).toBe(true);
    const fine = await new CanvasData(fixtureApi()).level(
      { id: "area:serving", level: "area", label: "server and router", node: null },
      { granularity: "symbols" },
    );
    expect(fine.items.find((i) => i.card.id === "file:src/server.rs")!.inner!.cards.map((c) => c.kind)).toEqual(["function", "function"]);
  });

  it("opens a module as its children and a file as its symbols", async () => {
    const data = new CanvasData(fixtureApi());
    const mod = await data.level({ id: "mod:src", level: "module", label: "src", node: null });
    expect(mod.items).toHaveLength(5);
    expect(mod.links).toHaveLength(7);
    const file = await data.level({ id: "file:src/server.rs", level: "file", label: "server.rs", node: "server_rs" });
    expect(file.noun).toBe("symbols");
    expect(file.items.map((i) => i.card.kind)).toEqual(["function", "function"]);
  });

  it("loads containers only for the children that can be on screen", async () => {
    const api = fixtureApi();
    await new CanvasData(api).level({ id: "mod:src", level: "module", label: "src", node: null }, { granularity: "symbols", budget: 3 });
    // Two cards plus the +N more: server.rs and store.rs are the most connected and have two symbols each.
    const loaded = api.calls.filter((c) => c.startsWith("file:"));
    expect(loaded.length).toBeLessThanOrEqual(2);
  });

  it("does not load containers for children in hidden categories", async () => {
    const api = fixtureApi();
    const opts = { granularity: "symbols" as const, budget: 3 };
    await new CanvasData(api).level({ id: "mod:src", level: "module", label: "src", node: null }, { ...opts, hidden: ["code"] });
    expect(api.calls.filter((c) => c.startsWith("file:"))).toEqual([]);
    await new CanvasData(api).level({ id: "mod:src", level: "module", label: "src", node: null }, { ...opts, hidden: ["test"] });
    expect(api.calls.filter((c) => c.startsWith("file:")).length).toBeGreaterThan(0);
  });

  it("draws a container whose view cannot be read as a plain card", async () => {
    const api = fixtureApi();
    const failing: CanvasApi = {
      repo: api.repo,
      hierarchy: (id) => (id === "file:src/server.rs" ? Promise.reject(new Error("gone")) : api.hierarchy(id)),
    };
    const lv = await new CanvasData(failing).level({ id: "mod:src", level: "module", label: "src", node: null }, { granularity: "symbols" });
    expect(lv.items.find((i) => i.card.id === "file:src/server.rs")!.inner).toBeNull();
  });

  it("falls back to the top of the hierarchy when there are no areas", async () => {
    const api = fixtureApi();
    const lv = await new CanvasData({ ...api, repo: async () => ({ ...(await api.repo()), areas: [] }) }).level(null);
    expect(lv.items.map((i) => i.card.id)).toEqual(["pkg:pebble"]);
  });

  it("builds the breadcrumb down to an item or an area, and none for an unknown id", async () => {
    const data = new CanvasData(fixtureApi());
    expect((await data.trailTo("file:src/server.rs"))!.map((c) => c.id)).toEqual(["repo", "area:serving", "mod:src", "file:src/server.rs"]);
    expect((await data.trailTo("area:storage"))!.map((c) => c.level)).toEqual(["repo", "area"]);
    expect((await data.trailTo("repo"))!.map((c) => c.id)).toEqual(["repo"]);
    expect(await data.trailTo("nowhere")).toBeNull();
  });

  it("says when an area is gone", async () => {
    await expect(new CanvasData(fixtureApi()).level({ id: "area:nope", level: "area", label: "nope", node: null })).rejects.toThrow(/no area nope/);
  });
});

describe("reads", () => {
  it("never reads more than six views at once, however the reads nest", async () => {
    const base = fixtureApi();
    let running = 0;
    let most = 0;
    const repo = await base.repo();
    // Three copies of each area: 18 member reads, all wanted at once.
    const areas = [0, 1, 2].flatMap((k) => repo.areas.map((a) => ({ ...a, id: `${a.id}:${k}` })));
    const api: CanvasApi = {
      repo: async () => ({ ...repo, areas }),
      hierarchy: async (id) => {
        running++;
        most = Math.max(most, running);
        await new Promise((r) => setTimeout(r, 1));
        running--;
        return base.hierarchy(id);
      },
    };
    // The top level reads every area's members and their parents, nested.
    await new CanvasData(api).level(null);
    expect(most).toBe(6);
  });
});

describe("Limiter", () => {
  it("keeps at most max calls running, hands slots on in order, and frees them on failure", async () => {
    const limit = new Limiter(2);
    let running = 0;
    let most = 0;
    const order: number[] = [];
    const f = (n: number) => async () => {
      running++;
      most = Math.max(most, running);
      await new Promise((r) => setTimeout(r, 1));
      running--;
      order.push(n);
      if (n === 3) throw new Error("no");
      return n;
    };
    const all = await Promise.allSettled([1, 2, 3, 4, 5, 6].map((n) => limit.run(f(n))));
    expect(all.map((r) => r.status)).toEqual(["fulfilled", "fulfilled", "rejected", "fulfilled", "fulfilled", "fulfilled"]);
    expect(most).toBe(2);
    expect(order).toEqual([1, 2, 3, 4, 5, 6]);
    expect(await limit.run(async () => "after")).toBe("after");
  });
});
