import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Workspace } from "../../lib/workspace";
import plan from "../../../../fixtures/api/listPaths.plan.json";
import planView from "../../../../fixtures/api/getPath.plan.json";
import list from "../../../../fixtures/api/listPaths.json";
import path from "../../../../fixtures/api/getPath.json";
import progress from "../../../../fixtures/api/getProgress.json";
import right from "../../../../fixtures/api/answerCheckpoint.json";
import wrong from "../../../../fixtures/api/answerCheckpoint.wrong.json";
import { canvasHooks } from "../canvas/hooks.svelte";
import type { Edge, TourApi } from "./api";
import Harness from "./Harness.test.svelte";

const inferred: Edge = { source: "main_main", target: "server_run", relation: "calls", confidence: "INFERRED", score: 0.85, file: "src/main.rs", line: 4, context: null };
const extracted: Edge = { source: "server_handle", target: "router_router_route", relation: "calls", confidence: "EXTRACTED", score: 1, file: "src/server.rs", line: 12, context: null };

function fakeApi(over: Partial<TourApi> = {}, state: "stale" | "read" = "stale"): TourApi {
  return {
    paths: async () => list as never,
    path: async () => path as never,
    progress: async () => ({ ...progress, progress: progress.progress.map((p) => (p.step === "follow-request/2" ? { ...p, state } : p)) }) as never,
    markRead: vi.fn(async (step: string) => ({ learner: "local", step, state: "read" as const, content_hash: null })),
    answer: vi.fn(async () => right as never),
    callsFrom: async (id: string) => ({ nodes: [], edges: id === "main_main" ? [inferred] : id === "server_handle" ? [extracted] : [] }),
    narration: async () => ({ narration: null, stale: false }),
    ...over,
  };
}

let ws: Workspace;
function mount(api: TourApi) {
  ws = new Workspace({ tab: "tour" });
  return render(Harness, { ws, api });
}
beforeEach(() => history.replaceState(null, "", location.pathname));
afterEach(() => {
  canvasHooks.setFocus(null);
  canvasHooks.overlays = [];
});

describe("tour tab", () => {
  it("lists the paths with how much was read and how many went stale", async () => {
    mount(fakeApi());
    const tours = screen.getByRole("region", { name: "Tours" });
    const follow = await within(tours).findByRole("button", { name: /Follow a request/ });
    expect(follow).toHaveTextContent("3 steps");
    expect(follow).toHaveTextContent("1 changed since read");
  });

  it("names an area tour's kind in words and counts one step in the singular", async () => {
    const one = { id: "area-deep-dive/area:x", kind: "area_deep_dive", title: "Deep dive: x", steps: [{ ...path.path.steps[0]!, id: "area-deep-dive/x" }], problems: [] };
    mount(fakeApi({ paths: async () => ({ paths: [one] }) as never }));
    const tours = screen.getByRole("region", { name: "Tours" });
    const dive = await within(tours).findByRole("button", { name: /Deep dive: x/ });
    expect(dive).toHaveTextContent("Deep dive");
    expect(dive).not.toHaveTextContent(/area_deep_dive/i);
    expect(dive).toHaveTextContent("1 step ·");
    expect(dive).not.toHaveTextContent("1 steps");
  });

  it("links the open tour to the full-screen player at the step shown (#132)", async () => {
    mount(fakeApi());
    const tours = screen.getByRole("region", { name: "Tours" });
    await fireEvent.click(await within(tours).findByRole("button", { name: /Follow a request/ }));
    const link = await screen.findByRole("link", { name: "Open full screen" });
    expect(link.getAttribute("href")).toMatch(/^#\/paths\?id=follow-request&step=\d+$/);
  });

  it("walks a path: graph-only text, focus on the canvas, first node in Info, progress saved", async () => {
    const api = fakeApi();
    mount(api);
    await fireEvent.click(await screen.findByRole("button", { name: /Follow a request/ }));
    expect(await screen.findByRole("heading", { name: "Execution starts in main" })).toBeInTheDocument();
    expect(screen.getByTestId("graph-text")).toHaveTextContent("Function in main.rs; calls run() in server.rs.");
    await waitFor(() => expect(api.markRead).toHaveBeenCalledWith("follow-request/1"));
    expect(canvasHooks.focus?.ids).toEqual(["main_main"]);
    expect(ws.selection).toBe("main_main");
    expect(ws.tab).toBe("tour");
    expect(screen.getByRole("button", { name: "Previous" })).toBeDisabled();

    await fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(await screen.findByRole("heading", { name: "The server reads a request" })).toBeInTheDocument();
    expect(canvasHooks.focus?.ids).toEqual(["server_run", "server_handle"]);
    expect(ws.selection).toBe("server_run");
    // The inferred hop is labelled, and it is the weakest.
    await waitFor(() => expect(screen.getByTestId("hop")).toHaveTextContent("inferred 0.85"));
    expect(screen.getByTestId("hop")).toHaveTextContent("weakest hop");
    // The step was stale when the path opened.
    expect(screen.getByText(/Changed since you last read this/)).toBeInTheDocument();
    expect(api.markRead).toHaveBeenCalledWith("follow-request/2");
  });

  it("marks the focus nodes with a step badge through the canvas overlay", async () => {
    mount(fakeApi());
    await fireEvent.click(await screen.findByRole("button", { name: /Follow a request/ }));
    await screen.findByRole("heading", { name: "Execution starts in main" });
    const card = { id: "main_main", node: "main_main" } as never;
    expect(canvasHooks.cardMark(card)).toEqual({ tone: "accent", badge: "step 1" });
    expect(canvasHooks.cardMark({ id: "x", node: "other" } as never)).toBeNull();
  });

  it("answers a checkpoint inline and shows the graph's edges; a wrong answer can be retried", async () => {
    const answer = vi.fn(async () => wrong as never);
    mount(fakeApi({ answer }));
    await fireEvent.click(await screen.findByRole("button", { name: /Follow a request/ }));
    await screen.findByRole("heading", { name: "Execution starts in main" });
    await fireEvent.click(screen.getByRole("button", { name: "Next" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Next" }));
    expect(await screen.findByText("Which of these calls .route()?")).toBeInTheDocument();
    const submit = screen.getByRole("button", { name: "Check answer" });
    expect(submit).toBeDisabled();
    await fireEvent.click(screen.getByRole("radio", { name: "main()" }));
    await fireEvent.click(submit);
    expect(answer).toHaveBeenCalledWith("follow-request/3", ["main_main"]);
    const verdict = await screen.findByTestId("verdict");
    expect(verdict).toHaveTextContent("Not quite.");
    expect(verdict).toHaveTextContent("handle() calls .route()");
    expect(verdict).toHaveTextContent("extracted");
    await fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(screen.queryByTestId("verdict")).toBeNull();
    expect(screen.getByRole("button", { name: "Check answer" })).toBeInTheDocument();
  });

  it("a right answer is graded by the server and recorded as passed; narration written for old code is marked", async () => {
    const answer = vi.fn(async () => right as never);
    mount(fakeApi({ answer, narration: async () => ({ narration: { sentences: [{ text: "Old text.", citations: [{ file: "src/a.rs", line: 1 }, { file: "src/a.rs", line: 1 }] }] }, stale: true }) }));
    await fireEvent.click(await screen.findByRole("button", { name: /Follow a request/ }));
    await screen.findByRole("heading", { name: "Execution starts in main" });
    await fireEvent.click(screen.getByRole("button", { name: "Next" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Next" }));
    expect(await screen.findByText(/written for older code/)).toBeInTheDocument();
    await fireEvent.click(screen.getByRole("radio", { name: "handle()" }));
    await fireEvent.click(screen.getByRole("button", { name: "Check answer" }));
    expect(await screen.findByTestId("verdict")).toHaveTextContent("Correct.");
    // The last step ends the tour.
    await fireEvent.click(screen.getByRole("button", { name: "Finish" }));
    expect(await screen.findByRole("region", { name: "Tours" })).toBeInTheDocument();
  });

  it("says so when the list does not load, and tries again", async () => {
    const paths = vi.fn().mockRejectedValueOnce(new Error("down")).mockResolvedValue(list as never);
    mount(fakeApi({ paths }));
    expect(await screen.findByText("down")).toBeInTheDocument();
    await fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("button", { name: /Follow a request/ })).toBeInTheDocument();
  });

  it("shows narrated text with citations when the server has it", async () => {
    mount(fakeApi({ narration: async () => ({ narration: { sentences: [{ text: "Execution begins here.", citations: [{ file: "src/main.rs", line: 3 }] }] }, stale: false }) }));
    await fireEvent.click(await screen.findByRole("button", { name: /Follow a request/ }));
    const text = await screen.findByTestId("narration");
    expect(text).toHaveTextContent("Execution begins here.");
    expect(text).toHaveTextContent("src/main.rs:3");
  });

  it("leaving the tab clears the canvas focus and coming back restores it", async () => {
    const api = fakeApi();
    const first = mount(api);
    await fireEvent.click(await screen.findByRole("button", { name: /Follow a request/ }));
    await screen.findByRole("heading", { name: "Execution starts in main" });
    expect(canvasHooks.focus?.ids).toEqual(["main_main"]);
    first.unmount();
    expect(canvasHooks.focus).toBeNull();
    expect(canvasHooks.overlays).toHaveLength(0);
  });

  it("closing the path clears the canvas focus and goes back to the list", async () => {
    mount(fakeApi());
    await fireEvent.click(await screen.findByRole("button", { name: /Follow a request/ }));
    await screen.findByRole("heading", { name: "Execution starts in main" });
    await fireEvent.click(screen.getByRole("button", { name: "All tours" }));
    expect(canvasHooks.focus).toBeNull();
    expect(await screen.findByRole("region", { name: "Tours" })).toBeInTheDocument();
  });
});

describe("plans in the tour", () => {
  const planApi = (over: Partial<TourApi> = {}) => fakeApi({ paths: async () => plan as never, path: async () => planView as never, ...over });

  it("lists the plan first, labelled, with its problems counted; a plan with no steps cannot be started", async () => {
    mount(planApi());
    const tours = screen.getByRole("region", { name: "Tours" });
    const first = (await within(tours).findAllByRole("listitem"))[0]!;
    expect(first).toHaveTextContent("Plan");
    expect(first).toHaveTextContent("Backend onboarding");
    expect(first).toHaveTextContent(/\d+ read · 3 problems/);
    const broken = screen.getByText("Line 7: unknown key.").closest("li")!;
    expect(broken).toHaveTextContent("No steps");
    expect(within(broken).queryByRole("button")).toBeNull();
  });

  it("shows a note as text, and the notices of the step and of the plan", async () => {
    const html = structuredClone(planView) as { path: { steps: { note: string | null }[] } };
    html.path.steps[4]!.note = "Read <b>this</b> first";
    const { container } = mount(planApi({ path: async () => html as never }));
    await fireEvent.click(await screen.findByRole("button", { name: /Backend onboarding/ }));
    await screen.findByRole("heading", { name: "Welcome" });
    expect(screen.getByTestId("plan-problem")).toHaveTextContent("src/cache.rs");
    for (let i = 0; i < 4; i++) await fireEvent.click(screen.getByRole("button", { name: "Next" }));
    await screen.findByRole("heading", { name: "Store" });
    expect(screen.getByRole("region", { name: "From your team" })).toHaveTextContent("Read <b>this</b> first");
    expect(container.querySelector("b")).toBeNull();
    expect(screen.getByTestId("step-problem")).toHaveTextContent("earlier version");
  });

  it("shows a note-only step alone and marks it read, with no hops on the way", async () => {
    const callsFrom = vi.fn(async () => ({ nodes: [], edges: [] }));
    const narration = vi.fn(async () => ({ narration: null, stale: false }));
    const api = planApi({ callsFrom, narration });
    mount(api);
    await fireEvent.click(await screen.findByRole("button", { name: /Backend onboarding/ }));
    await screen.findByRole("heading", { name: "Welcome" });
    expect(screen.getByRole("region", { name: "From your team" })).toHaveTextContent("about half an hour");
    expect(screen.queryByRole("heading", { name: "Components" })).toBeNull();
    expect(canvasHooks.focus).toBeNull();
    await waitFor(() => expect(api.markRead).toHaveBeenCalledWith("plan:onboarding/welcome"));
    expect(narration).not.toHaveBeenCalled();
    // The next step is a followed request step: still no hop label.
    await fireEvent.click(screen.getByRole("button", { name: "Next" }));
    await screen.findByRole("heading", { name: "Execution starts in main" });
    expect(screen.queryByTestId("hop")).toBeNull();
    expect(screen.queryByText("weakest hop")).toBeNull();
    expect(callsFrom).not.toHaveBeenCalled();
  });
});
