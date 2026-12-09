import { describe, expect, it, vi } from "vitest";
import repo from "../../../../fixtures/api/getRepo.json";
import node from "../../../../fixtures/api/getNode.json";
import { inBatches, MapData, type MapApi } from "./data";
import { OTHER_AREAS } from "./model";
import { synthetic, syntheticApi } from "./testing/synthetic";

describe("MapData on the synthetic repository", () => {
  const api = () => syntheticApi(synthetic());

  it("opens an area into its members with the links between them", async () => {
    const d = new MapData(api());
    const f = await d.frame("area:a00");
    expect(f.items.map((i) => i.key)).toEqual(["mod:m00", "mod:m01"]);
    expect(f.level).toBe(1);
    expect(f.edges.map((e) => [e.source, e.target])).toContainEqual(["mod:m00", "mod:m01"]);
  });

  it("opens a module into files and a file into symbols", async () => {
    const d = new MapData(api());
    const m = await d.frame("mod:m03");
    expect(m.level).toBe(2);
    expect(m.items).toHaveLength(8);
    const f = await d.frame("file:m03/f2.rs");
    expect(f.level).toBe(3);
    expect(f.items[0]!.area).toBe("area:a01");
  });

  it("locates a deep node in the frame of its file", async () => {
    const d = new MapData(api());
    expect(await d.locate("m03_f2_s5")).toEqual({ frame: "file:m03/f2.rs", key: "sym:m03_f2_s5" });
    expect(await d.locate("m00_f0_s0_m")).toEqual({ frame: "sym:m00_f0_s0", key: "sym:m00_f0_s0_m" });
    const trail = await d.trail("file:m03/f2.rs");
    expect(trail.map((c) => c.id)).toEqual([null, "area:a01", "mod:m03", "file:m03/f2.rs"]);
  });

  it("goes up from a member to its area and from an area to the top", async () => {
    const d = new MapData(api());
    // Above the areas, the hierarchy root is the top level itself.
    expect(await d.parentOf("pkg:core")).toBeNull();
    expect(await d.parentOf("mod:m04")).toBe("area:a02");
    expect(await d.parentOf("area:a02")).toBeNull();
    // Folded areas: their members go up to the "more areas" node.
    expect(await d.parentOf("mod:m13")).toBe(OTHER_AREAS);
  });

  it("colours each child by its own area above the areas", async () => {
    const d = new MapData(api());
    const f = await d.frame("pkg:core");
    expect(f.items.map((i) => i.area)).toEqual(["area:a00", "area:a00", "area:a01", "area:a01", "area:a02", OTHER_AREAS, "area:a04"]);
  });

  it("reports a member that fails to load instead of drawing a stand-in", async () => {
    const a = api();
    const real = a.hierarchy;
    a.hierarchy = async (id) => (id === "mod:m01" ? Promise.reject(new Error("boom")) : real(id));
    await expect(new MapData(a).frame("area:a00")).rejects.toThrow("boom");
  });

  it("caches views: going back to a frame asks the server once", async () => {
    const a = api();
    const spy = vi.spyOn(a, "hierarchy");
    const d = new MapData(a);
    await d.frame("mod:m01");
    await d.frame("mod:m01");
    expect(spy).toHaveBeenCalledTimes(1);
  });
});

describe("inBatches", () => {
  it("keeps order and runs at most six at once", async () => {
    let running = 0;
    let peak = 0;
    const out = await inBatches(Array.from({ length: 20 }, (_, i) => i), async (i) => {
      peak = Math.max(peak, ++running);
      await new Promise((r) => setTimeout(r, 1));
      running--;
      return i * 2;
    });
    expect(out).toEqual(Array.from({ length: 20 }, (_, i) => i * 2));
    expect(peak).toBe(6);
  });
});

describe("MapData on the fixtures", () => {
  it("locates the fixture node from its ancestors", async () => {
    const api: MapApi = {
      repo: async () => structuredClone(repo) as never,
      hierarchy: async () => {
        throw new Error("not needed");
      },
      node: async () => structuredClone(node) as never,
    };
    const d = new MapData(api);
    const at = await d.locate("router_router_route");
    expect(at.key).toBe(node.ancestors.at(-1)!.id);
    expect(at.frame).toBe(node.ancestors.at(-2)!.id);
  });

  it("refuses a view answered for another item", async () => {
    const api: MapApi = {
      repo: async () => structuredClone(repo) as never,
      hierarchy: async () => synthetic().hierarchy("repo")!,
      node: async () => structuredClone(node) as never,
    };
    await expect(new MapData(api).frame("mod:src")).rejects.toThrow(/answered for repo/);
  });
});
