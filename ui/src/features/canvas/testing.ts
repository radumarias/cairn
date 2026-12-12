// Test helpers: the contract's mock answers as a canvas API.
import repoJson from "../../../../fixtures/api/getRepo.json?raw";
import rootJson from "../../../../fixtures/api/getHierarchy.json?raw";
import fileJson from "../../../../fixtures/api/getHierarchy.file.json?raw";
import moduleJson from "../../../../fixtures/api/getHierarchy.module.json?raw";
import systemRepoJson from "../../../../fixtures/api/getRepo.system.json?raw";
import systemRootJson from "../../../../fixtures/api/getHierarchy.system.json?raw";
import type { CanvasApi } from "./data";
import type { HierarchyView, RepoSummary } from "./model";

/** The contract's mocks, with a view for every item they name. */
export function fixtureApi(extra: HierarchyView[] = []): CanvasApi & { calls: string[] } {
  const repo = JSON.parse(repoJson) as RepoSummary;
  const root = JSON.parse(rootJson) as HierarchyView;
  const mod = JSON.parse(moduleJson) as HierarchyView;
  const file = JSON.parse(fileJson) as HierarchyView;
  const calls: string[] = [];
  const views = new Map<string, HierarchyView>([
    [root.item.id, root],
    [mod.item.id, mod],
    [file.item.id, file],
  ]);
  for (const c of mod.children) {
    if (views.has(c.id)) continue;
    views.set(c.id, { item: c, children: [], links: [], nodes: mod.nodes.filter((n) => n.id === c.node) });
  }
  const tests: HierarchyView["item"] = { id: "mod:tests", level: "module", label: "tests", parent: "pkg:pebble", children: [], node: null, counts: [] };
  views.set(tests.id, { item: tests, children: [], links: [], nodes: [] });
  // The package between the root and the modules.
  for (const c of root.children) {
    if (!views.has(c.id)) views.set(c.id, { item: c, children: [mod.item, tests], links: [], nodes: [] });
  }
  for (const v of extra) views.set(v.item.id, v);
  return {
    calls,
    repo: async () => repo,
    hierarchy: async (id) => {
      calls.push(id ?? "");
      const v = views.get(id ?? root.item.id);
      if (!v) throw new Error(`no view ${id}`);
      return structuredClone(v);
    },
  };
}


/** The system mocks: the root view and its repositories; every other item cannot be read (the canvas then draws it plain). */
export function systemApi(): CanvasApi {
  const repo = JSON.parse(systemRepoJson) as RepoSummary;
  const root = JSON.parse(systemRootJson) as HierarchyView;
  return {
    repo: async () => repo,
    hierarchy: async (id) => {
      if (!id || id === root.item.id) return structuredClone(root);
      const item = root.children.find((c) => c.id === id);
      if (!item) throw new Error(`no view ${id}`);
      return { item: structuredClone(item), children: [], links: [], nodes: [] };
    },
  };
}
