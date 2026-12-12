import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import hierarchy from "../../../../../fixtures/api/getHierarchy.json";
import { Workspace, WorkspaceData } from "../../../lib/workspace";
import Harness from "./FilterBar.harness.svelte";

describe("FilterBar", () => {
  it("shows chips with counts, toggles categories and switches granularity", async () => {
    const ws = new Workspace({ view: "map" });
    const data = new WorkspaceData({
      repo: () => Promise.reject(new Error("unused")),
      hierarchy: () => Promise.resolve(hierarchy as never),
      node: () => Promise.reject(new Error("unused")),
    });
    render(Harness, { ws, data });
    const code = await screen.findByRole("button", { name: /Code/ });
    expect(code.textContent).toContain("5");
    expect(screen.queryByRole("button", { name: /Docs/ })).toBeNull();
    await fireEvent.click(code);
    expect(ws.hidden).toEqual(["code"]);
    expect(code.getAttribute("aria-pressed")).toBe("false");
    await fireEvent.click(screen.getByRole("button", { name: "+ Symbols" }));
    expect(ws.granularity).toBe("symbols");
    await waitFor(() => expect(code.textContent).toContain("14"));
  });

  describe("in a system", () => {
    const crumbs = [
      { id: "system", level: "system", label: "notes", node: null },
      { id: "repo:core", level: "repo", label: "core", node: null },
    ] as const;
    async function scopeAsked(trail: readonly (typeof crumbs)[number][]) {
      const ws = new Workspace({ view: "map" });
      ws.dispatch({ type: "trail", trail: [...trail], for: null });
      const asked: (string | undefined)[] = [];
      const data = new WorkspaceData({
        repo: () => Promise.reject(new Error("unused")),
        hierarchy: (id) => (asked.push(id), Promise.resolve(hierarchy as never)),
        node: () => Promise.reject(new Error("unused")),
      });
      render(Harness, { ws, data });
      await screen.findByRole("button", { name: /Code/ });
      return asked;
    }
    it("counts the repository when it is the scope", async () => {
      expect(await scopeAsked(crumbs)).toEqual(["repo:core"]);
    });
    it("counts the repository of an area", async () => {
      const area = { id: "area:x", level: "area", label: "x", node: null } as const;
      expect(await scopeAsked([...crumbs, area] as never)).toEqual(["repo:core"]);
    });
    it("counts everything for the system item", async () => {
      expect(await scopeAsked(crumbs.slice(0, 1))).toEqual([undefined]);
    });
  });
});
