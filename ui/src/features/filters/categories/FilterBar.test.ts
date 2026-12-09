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
});
