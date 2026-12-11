import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, describe, expect, it } from "vitest";
import empty from "../../../../fixtures/api/getTeam.empty.json";
import team from "../../../../fixtures/api/getTeam.json";
import teamPlan from "../../../../fixtures/api/getTeam.plan.json";
import unusable from "../../../../fixtures/api/getTeam.unusable.json";
import paths from "../../../../fixtures/api/listPaths.json";
import report from "../../../../fixtures/api/getProgress.json";
import type { ProgressData } from "./model";
import Route from "./Route.svelte";
import { teamHref, teamLocation, tally, tallyText, memberStates, type TeamData, type TeamView } from "./team";

const plan = {
  id: "plan:onboarding",
  title: "Onboarding",
  kind: "plan",
  problems: [{ kind: "target_missing", step: "plan:onboarding/store-trait", message: "Symbol Store was not found." }],
  steps: [
    { id: "plan:onboarding/welcome", title: "Welcome", focus: [], source: null, note: "Hi" },
    { id: "plan:onboarding/store-trait", title: "The store", focus: [], source: null, note: null },
  ],
};
const allPaths = { paths: [...paths.paths, plan] };
const progress = { report, paths } as unknown as ProgressData;
const dataOf = (t: unknown): TeamData => ({ team: t as TeamView, paths: allPaths as unknown as TeamData["paths"] });

const open = async (hash: string, t: unknown) => {
  location.hash = hash;
  render(Route, { load: async () => progress, loadTeamData: async () => dataOf(t) });
};
afterEach(() => (location.hash = ""));

describe("team model", () => {
  it("counts steps done and changed per path", () => {
    const states = memberStates(team.members[0] as never);
    const fr = paths.paths.find((p) => p.id === "follow-request")!;
    expect(tallyText(tally(fr as never, states))).toBe("2 of 3, 1 changed since");
  });
  it("reads the fragment", () => {
    expect(teamLocation("#/progress?view=team")).toEqual({ team: true, plan: null });
    expect(teamLocation(teamHref("plan:onboarding"))).toEqual({ team: true, plan: "plan:onboarding" });
    expect(teamLocation("#/progress").team).toBe(false);
    expect(teamLocation("#/map?view=team").team).toBe(false);
  });
});

describe("team view", () => {
  it("shows a row per member, a column per plan and path, problems, dates and unreadable files", async () => {
    await open("#/progress?view=team", team);
    await screen.findByText("Ana");
    const table = screen.getAllByRole("table")[0]!;
    const heads = within(table).getAllByRole("columnheader").map((h) => h.textContent);
    expect(heads[0]).toBe("Member");
    expect(heads[1]).toContain("Onboarding");
    expect(heads[1]).toContain("1 problem");
    expect(heads.length).toBe(1 + allPaths.paths.length);
    expect(within(table).getAllByRole("row").length).toBe(3);
    expect(screen.getByText("2 of 3, 1 changed since")).toBeTruthy();
    expect(screen.getByText(/cairn-progress-bo.json, 2026-11-27/)).toBeTruthy();
    expect(screen.getByText(/2 records are for steps not in this checkout/)).toBeTruthy();
    expect(screen.getByText(/notes.json/)).toBeTruthy();
    expect(screen.getByText(/This file is not a progress export\./)).toBeTruthy();
    expect(screen.getByText(/Compared with the code in this checkout/)).toBeTruthy();
  });

  it("shows a chosen plan's steps against the members", async () => {
    await open("#/progress?view=team&plan=plan%3Aonboarding", teamPlan);
    await screen.findByRole("heading", { name: "Onboarding" });
    expect(screen.getByText("Symbol Store was not found.")).toBeTruthy();
    const table = screen.getAllByRole("table")[1]!;
    const rows = within(table).getAllByRole("row");
    expect(rows[0]!.textContent).toContain("Ana");
    // A step with no code, no focus and a note is a heading: no number, as in the player.
    expect(within(rows[1]!).getAllByRole("rowheader")[0]!.textContent).toBe("Welcome");
    expect(within(rows[1]!).getAllByRole("cell").map((c) => c.textContent)).toEqual(["read", "read"]);
    expect(within(rows[2]!).getAllByRole("cell").map((c) => c.textContent)).toEqual(["not read", "changed since"]);
  });

  it("says where to save files and that they stay out of git, with nothing in the folder", async () => {
    await open("#/progress?view=team", empty);
    await screen.findByText(/\.cairn\/team\//);
    expect(screen.getByText(/out of git/)).toBeTruthy();
  });

  it("shows a top message and not the advice", async () => {
    await open("#/progress?view=team", unusable);
    await screen.findByText(/is a symbolic link/);
    expect(screen.queryByText(/out of git/)).toBeNull();
  });

  it("says how many files were left out", async () => {
    await open("#/progress?view=team", { ...team, not_read: 3 });
    await screen.findByText(/3 files were left out/);
  });

  it("renders names from a file as text", async () => {
    const evil = { ...team, members: [{ ...team.members[0], learner: "<img src=x onerror=alert(1)>", file: "<b>x</b>.json" }], unreadable: [{ file: "<i>y</i>", message: "<u>m</u>" }] };
    const { container } = render(Route, { load: async () => progress, loadTeamData: async () => dataOf(evil) });
    location.hash = "#/progress?view=team";
    await waitFor(() => screen.getByText("<img src=x onerror=alert(1)>"));
    expect(container.querySelector("img, b, i, u")).toBeNull();
  });

  it("offers to try again when the team view fails to load", async () => {
    let n = 0;
    location.hash = "#/progress?view=team";
    render(Route, {
      load: async () => progress,
      loadTeamData: async () => {
        if (n++ === 0) throw new Error("restarting");
        return dataOf(team);
      },
    });
    await screen.findByText(/restarting/);
    await fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await screen.findByText("Ana");
  });

  it("is reached by a link on the page, and the plain page stays as it was", async () => {
    location.hash = "#/progress";
    render(Route, { load: async () => progress, loadTeamData: async () => dataOf(team) });
    const link = await screen.findByRole("link", { name: "Team view" });
    expect(link.getAttribute("href")).toBe("#/progress?view=team");
    expect(screen.getByText("Coverage by area")).toBeTruthy();
    expect(screen.queryByRole("table")).toBeNull();
  });
});
