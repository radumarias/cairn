import { render, screen, within } from "@testing-library/svelte";
import { expect, it } from "vitest";
import hierarchy from "../../../fixtures/api/getHierarchy.system.json";
import system from "../../../fixtures/api/getRepo.system.json";
import type { Schemas } from "../api/client";
import { Workspace, WorkspaceData, type Crumb } from "../lib/workspace";
import Breadcrumb from "./Breadcrumb.svelte";
import Harness from "./Side.harness.svelte";

const view = hierarchy as Schemas["HierarchyView"];
const data = new WorkspaceData({
  repo: async () => system as Schemas["RepoSummary"],
  hierarchy: async (id) => {
    if (!id || id === "system") return view;
    const item = view.children.find((c) => c.id === id)!;
    if (item.id.startsWith("repo:")) {
      const pkg: Schemas["HierarchyItem"] = { id: `pkg:${item.label}`, level: "package", label: item.label, parent: item.id, children: [], node: null, counts: [] };
      return { item, children: [pkg], links: [], nodes: [] };
    }
    return { item, children: [], links: [], nodes: [] };
  },
  node: () => Promise.reject(new Error("unused")),
});
const crumbs = (...c: [Crumb["level"], string, string][]): Crumb[] => c.map(([level, id, label]) => ({ level, id, label, node: null }));
const root = crumbs(["system", "system", "notes"]);

it("shows a repository's README opening, entry points and its links to the others", async () => {
  const ws = new Workspace({ view: "explore", trail: [...root, ...crumbs(["repo", "repo:core", "core"])] });
  render(Harness, { ws, data, part: "info" });
  // core is used by cli: 2 calls + 1 crate_depends_on + 3 imports_from.
  const used = (await screen.findByRole("heading", { name: "Used by" })).nextElementSibling as HTMLElement;
  expect(screen.getByRole("heading", { name: "core" })).toBeInTheDocument();
  expect(screen.getByText(/notes-core is the core of the notes system/)).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Entry points" })).toBeInTheDocument();
  expect(await within(used).findByText("cli")).toBeInTheDocument();
  expect(used.textContent).toContain("6");
  expect(within(screen.getByRole("heading", { name: "Depends on" }).nextElementSibling as HTMLElement).queryByText("cli")).toBeNull();
  expect(screen.getByRole("heading", { name: "Shares types with" })).toBeInTheDocument();
});

it("lists depends on for the repository that calls, with entry points as links", async () => {
  const ws = new Workspace({ view: "explore", trail: [...root, ...crumbs(["repo", "repo:cli", "cli"])] });
  render(Harness, { ws, data, part: "info" });
  const dep = (await screen.findByRole("heading", { name: "Depends on" })).nextElementSibling as HTMLElement;
  expect(await within(dep).findByText("core")).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "main()" })).toHaveAttribute("href", "#/node?id=cli%3A%3Asrc_main_main");
});

it("shows the repositories as the top folders of the Files tab", async () => {
  const ws = new Workspace({ view: "explore", trail: root });
  render(Harness, { ws, data, part: "files" });
  const tree = await screen.findByRole("list", { name: "Files" });
  expect(within(tree).getAllByRole("button", { name: /^(cli|core)$/ }).map((b) => b.textContent)).toEqual(["cli", "core"]);
  expect(screen.getByText("System")).toBeInTheDocument();
});

it("reads system, repository, area on the breadcrumb", () => {
  const trail = crumbs(["system", "system", "notes"], ["repo", "repo:core", "core"], ["area", "area:file:core/src/lib.rs", "lib"]);
  render(Breadcrumb, { trail, onjump: () => {} });
  expect(screen.getAllByRole("listitem").map((li) => li.textContent?.replace(/\s+/g, " ").trim())).toEqual(["notes", "core", "Arealib"]);
  expect(screen.getByTitle("System: go up to notes")).toBeInTheDocument();
});
