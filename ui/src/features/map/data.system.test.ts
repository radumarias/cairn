import { describe, expect, it } from "vitest";
import repoSystem from "../../../../fixtures/api/getRepo.system.json";
import hierarchySystem from "../../../../fixtures/api/getHierarchy.system.json";
import { MapData, type MapApi } from "./data";
import { MAX_AREAS, OTHER_AREAS, type Area, type RepoSummary } from "./model";
import repository, { repositoryColor } from "./overlays/repository";
import { styleFrame } from "./style";

const summary = repoSystem as unknown as RepoSummary;
const api = (repo: RepoSummary = summary): MapApi => ({
  repo: async () => repo,
  hierarchy: async (id) => {
    if (id === "system") return hierarchySystem as never;
    throw new Error(`unexpected ${id}`);
  },
  node: async () => {
    throw new Error("unused");
  },
});

describe("MapData in a system", () => {
  it("draws one node per repository at the top, with the links between them marked crossing", async () => {
    const f = await new MapData(api()).frame(null);
    expect(f.items.map((i) => [i.key, i.kind, i.openable])).toEqual([
      ["repo:cli", "repo", true],
      ["repo:core", "repo", true],
    ]);
    expect(f.edges).toHaveLength(1);
    expect(f.edges[0]).toMatchObject({ source: "repo:cli", target: "repo:core", crossing: true });
    expect(f.edges[0]!.association).toBeUndefined();
    expect(f.items.map((i) => i.repo)).toEqual([
      { name: "cli", index: 0 },
      { name: "core", index: 1 },
    ]);
  });

  it("opens a repository into its own areas only", async () => {
    const d = new MapData(api());
    const f = await d.frame("repo:core");
    expect(f.title).toBe("core");
    expect(f.items.map((i) => i.key)).toEqual(summary.repos![1]!.areas);
    expect(f.items.every((i) => i.repo?.name === "core")).toBe(true);
    expect(f.edges.every((e) => !e.crossing)).toBe(true);
  });

  it("goes up from an area to its repository and from there to the top; the trail names both", async () => {
    const d = new MapData(api());
    const area = summary.repos![0]!.areas[0]!;
    expect(await d.parentOf(area)).toBe("repo:cli");
    expect(await d.parentOf("repo:cli")).toBeNull();
    expect((await d.trail(area)).map((c) => [c.id, c.label])).toEqual([
      [null, "notes"],
      ["repo:cli", "cli"],
      [area, expect.any(String)],
    ]);
  });

  it("folds each repository's areas on its own: never together", async () => {
    const mk = (repo: string, n: number): Area[] =>
      Array.from({ length: n }, (_, i) => ({
        id: `area:${repo}${i}`,
        name: `${repo}${i}`,
        members: [`file:${repo}/${i}`],
        size: i + 1,
        cohesion: 0,
        hubs: [],
        summary: null,
        complexity: null,
      }));
    const a = mk("a", 12);
    const b = mk("b", 12);
    const big = {
      ...summary,
      areas: [...a, ...b],
      area_links: [],
      repos: [
        { ...summary.repos![0]!, name: "a", item: "repo:a", areas: a.map((x) => x.id) },
        { ...summary.repos![1]!, name: "b", item: "repo:b", areas: b.map((x) => x.id) },
      ],
    } as RepoSummary;
    const d = new MapData(api(big));
    for (const r of ["a", "b"]) {
      const f = await d.frame(`repo:${r}`);
      expect(f.items).toHaveLength(MAX_AREAS);
      const other = f.items.at(-1)!;
      expect(other.key).toBe(`${OTHER_AREAS}:${r}`);
      expect(other.repo?.name).toBe(r);
      // Every folded area went to its own repository's node.
      expect(await d.parentOf(`file:${r}/0`)).toBe(`${OTHER_AREAS}:${r}`);
    }
  });

  it("colours nodes by repository through the overlay, with token colours", async () => {
    const d = new MapData(api());
    const f = await d.frame(null);
    await repository.prepare!(f);
    const s = styleFrame(f, { selected: null, overlays: [repository], areaColor: (a) => d.colorOf(a) });
    expect(s.nodes.get("repo:cli")!.color).toBe(repositoryColor(0));
    expect(s.nodes.get("repo:core")!.color).toBe(repositoryColor(1));
    expect(repositoryColor(0)).not.toBe(repositoryColor(1));
    expect(repository.legend!.map((l) => l.label)).toEqual(["cli", "core"]);
    expect(repository.systemOnly).toBe(true);
  });
});
