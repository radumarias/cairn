import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import list from "../../../../fixtures/api/listPaths.json";
import plan from "../../../../fixtures/api/listPaths.plan.json";
import planView from "../../../../fixtures/api/getPath.plan.json";
import view from "../../../../fixtures/api/getPath.json";
import right from "../../../../fixtures/api/answerCheckpoint.json";
import wrong from "../../../../fixtures/api/answerCheckpoint.wrong.json";
import narrated from "../../../../fixtures/api/getNarration.json?raw";
import notNarrated from "../../../../fixtures/api/getNarration.empty.json?raw";
import type { PathsApi, Progress } from "./api";
import { canvasHooks } from "../canvas/hooks.svelte";
import Route from "./Route.svelte";
import { pathHref } from "./url";

const slice = (file: string, start: number, end: number) => ({ file, span: { start, end }, total_lines: 99, text: "line\n".repeat(end - start).concat("last") });

function fakeApi(over: Partial<PathsApi> = {}, rows: Progress[] = []): PathsApi {
  return {
    paths: async () => list as never,
    path: async () => view as never,
    progress: async () => rows,
    markRead: vi.fn(async (step: string) => ({ learner: "local", step, state: "read" as const, content_hash: null })),
    answer: vi.fn(async () => right as never),
    source: vi.fn(async (f: string, s: number, e: number) => slice(f, s, e)),
    node: vi.fn(async () => { throw new Error("no node"); }),
    ...over,
  };
}
const key = (k: string) => fireEvent.keyDown(document.body, { key: k });
const row = (step: string, state: Progress["state"]): Progress => ({ learner: "local", step, state, content_hash: null });

/** The lesson's narration slot reads `/api/narration` itself: answer it with `body`. */
function narration(body: string) {
  const fetch = vi.fn(async () => new Response(body));
  vi.stubGlobal("fetch", fetch);
  return fetch;
}

beforeEach(() => {
  location.hash = "";
  sessionStorage.clear();
  narration(notNarrated);
});
afterEach(() => {
  history.replaceState(null, "", location.pathname);
  vi.unstubAllGlobals();
});

describe("show on canvas", () => {
  it("focuses the step's nodes on the card canvas (#132)", async () => {
    location.hash = pathHref("follow-request");
    render(Route, { api: fakeApi() });
    await screen.findByText("Step 1 of 3");
    await fireEvent.click(screen.getByRole("button", { name: "Show on canvas" }));
    expect(canvasHooks.focus?.ids).toEqual(view.path.steps[0]!.focus);
    expect(location.hash).toBe("#/explore");
    canvasHooks.setFocus(null);
  });
});

describe("path list", () => {
  it("shows each path with its time estimate and steps read", async () => {
    location.hash = "#/paths";
    render(Route, { api: fakeApi({}, [row("follow-request/1", "read")]) });
    const link = await screen.findByRole("link", { name: /Follow a request/ });
    expect(link).toHaveTextContent("3 steps");
    expect(link).toHaveTextContent("about 5 min");
    expect(link).toHaveTextContent("1 of 3 read");
    expect(link.getAttribute("href")).toBe(pathHref("follow-request"));
  });

  it("separates a path's title from its kind for a screen reader (#133)", async () => {
    location.hash = "#/paths";
    render(Route, { api: fakeApi() });
    const link = await screen.findByRole("link", { name: /Follow a request/ });
    expect(link).toHaveTextContent(/Follow a request\. /);
  });
});

describe("player", () => {
  it("shows the narration of the step's own slot, each sentence with its citation", async () => {
    const fetch = narration(narrated);
    location.hash = pathHref("follow-request", 2);
    render(Route, { api: fakeApi() });
    await screen.findByText("Step 3 of 3");
    expect(await screen.findByText(/answers a read by asking the store/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "src/router.rs:15" })).toBeInTheDocument();
    // The narration replaces the fallback, and the step's slot (a node) is the one asked for.
    expect(screen.queryByText(/No agent explanation yet/)).toBeNull();
    const asked = fetch.mock.calls.map((c) => (c as unknown as [URL])[0]).find((u) => u.pathname.endsWith("/narration"))!;
    expect(asked.searchParams.get("kind")).toBe("node");
    expect(asked.searchParams.get("id")).toBe("router_router_route");
  });

  it("moves its own code view to a cited line instead of opening a second one", async () => {
    narration(narrated);
    location.hash = pathHref("follow-request", 2);
    render(Route, { api: fakeApi() });
    await screen.findByText("Step 3 of 3");
    const cite = await screen.findByRole("button", { name: "src/router.rs:15" });
    await waitFor(() => expect(document.querySelector(".code .cm-editor")).not.toBeNull());
    await fireEvent.click(cite);
    expect(screen.queryByRole("region", { name: /^Code at / })).toBeNull();
    expect(cite).toHaveAttribute("aria-expanded", "true");
    await waitFor(() => expect(document.querySelectorAll(".code .cm-hl-line")).toHaveLength(1));
    // Closing the citation takes the line mark off the code view.
    const own = document.querySelectorAll(".code .cm-hl-line").length;
    await fireEvent.click(cite);
    await waitFor(() => expect(document.querySelectorAll(".code .cm-hl-line").length).toBeGreaterThan(own));
    await fireEvent.click(cite);
    await fireEvent.click(screen.getByRole("button", { name: "src/router.rs:18" }));
    expect(screen.getByRole("button", { name: "src/router.rs:18" })).toHaveAttribute("aria-expanded", "true");
    // Another line the code view holds moves its mark; no peek opens.
    expect(screen.queryByRole("region", { name: /^Code at / })).toBeNull();
    await waitFor(() => expect(document.querySelectorAll(".code .cm-hl-line")).toHaveLength(1));
  });

  it("keeps a heading with the focus labels above the agent's sentences", async () => {
    narration(narrated);
    location.hash = pathHref("follow-request", 2);
    render(Route, { api: fakeApi() });
    await screen.findByText(/answers a read by asking the store/);
    expect(screen.getByTestId("lesson-about")).toHaveTextContent(/\S/);
  });

  it("completes a whole path with the keyboard alone, with no narration", async () => {
    const api = fakeApi();
    location.hash = pathHref("follow-request");
    render(Route, { api });
    await screen.findByText("Step 1 of 3");
    // Without narration the lesson shows the node's own words.
    expect(await screen.findByText("fn main()")).toBeInTheDocument();
    expect(screen.getByText("Function in main.rs; calls run() in server.rs.")).toBeInTheDocument();

    await key("n");
    await screen.findByText("Step 2 of 3");
    expect(await screen.findByText("Reads requests from standard input until it closes.")).toBeInTheDocument();
    await key("ArrowRight");
    await screen.findByText("Step 3 of 3");
    expect(location.hash).toBe(pathHref("follow-request", 2));

    // Checkpoint: choice 2 is server_handle.
    await key("2");
    expect(screen.getByRole("button", { name: /server_handle|handle\(\)/ })).toHaveAttribute("aria-pressed", "true");
    await key("Enter");
    const verdict = await screen.findByTestId("verdict");
    expect(verdict).toHaveTextContent("Correct.");
    expect(verdict).toHaveTextContent("calls");
    expect(verdict).toHaveTextContent("src/server.rs:21");
    expect(api.answer).toHaveBeenCalledWith("follow-request/3", ["server_handle"]);

    await waitFor(() => expect(api.markRead).toHaveBeenCalledTimes(3));
    expect(await screen.findByText(/You reached the end of this path/)).toBeInTheDocument();
  });

  it("answers wrong, shows the edge, and retries from the keyboard", async () => {
    const api = fakeApi({ answer: vi.fn(async () => wrong as never) });
    location.hash = pathHref("follow-request", 2);
    render(Route, { api });
    await screen.findByText("Step 3 of 3");
    await key("1");
    await key("Enter");
    expect(await screen.findByTestId("verdict")).toHaveTextContent("Not quite.");
    await key("r");
    await waitFor(() => expect(screen.queryByTestId("verdict")).toBeNull());
    expect(screen.getByRole("button", { name: /Check answer/ })).toBeDisabled();
  });

  it("leaves its keys alone while a modal dialog is open or a field has focus", async () => {
    location.hash = pathHref("follow-request", 0);
    render(Route, { api: fakeApi() });
    await screen.findByText("Step 1 of 3");
    // The search palette is open; focus has left it (a click on the page behind).
    const palette = document.createElement("div");
    palette.setAttribute("role", "dialog");
    palette.setAttribute("aria-modal", "true");
    const field = document.createElement("input");
    try {
      document.body.append(palette);
      await key("n");
      expect(screen.getByText("Step 1 of 3")).toBeInTheDocument();
      palette.remove();
      document.body.append(field);
      await fireEvent.keyDown(field, { key: "n" });
      expect(screen.getByText("Step 1 of 3")).toBeInTheDocument();
    } finally {
      // Left behind, a modal would block the keys of every later test.
      palette.remove();
      field.remove();
    }
    await key("n");
    await screen.findByText("Step 2 of 3");
  });

  it("goes back with p and not before the first step", async () => {
    location.hash = pathHref("follow-request", 1);
    render(Route, { api: fakeApi() });
    await screen.findByText("Step 2 of 3");
    await key("p");
    await screen.findByText("Step 1 of 3");
    await key("p");
    expect(screen.getByText("Step 1 of 3")).toBeInTheDocument();
  });

  it("resumes at the first step not yet read", async () => {
    location.hash = pathHref("follow-request");
    render(Route, { api: fakeApi({}, [row("follow-request/1", "read"), row("follow-request/2", "stale")]) });
    await screen.findByText("Step 2 of 3");
    expect(location.hash).toBe(pathHref("follow-request", 1));
  });

  it("marks a stale step in the list and says on the step that it changed", async () => {
    location.hash = pathHref("follow-request", 1);
    render(Route, { api: fakeApi({}, [row("follow-request/2", "stale")]) });
    await screen.findByText("Step 2 of 3");
    expect(screen.getByTestId("stale-note")).toHaveTextContent("Changed since you last read this.");
    const link = screen.getAllByRole("link").find((a) => a.textContent?.includes("changed since"))!;
    expect(link.querySelector(".mark")!.textContent).toBe("!");
  });

  it("drops the changed notice once the stale step's checkpoint is answered", async () => {
    location.hash = pathHref("follow-request", 2);
    render(Route, { api: fakeApi({}, [row("follow-request/3", "stale")]) });
    await screen.findByText("Step 3 of 3");
    expect(screen.getByTestId("stale-note")).toBeInTheDocument();
    await key("1");
    await key("Enter");
    await waitFor(() => expect(screen.queryByTestId("stale-note")).toBeNull());
  });

  it("shows no changed notice on a step that is not stale", async () => {
    location.hash = pathHref("follow-request", 0);
    render(Route, { api: fakeApi({}, [row("follow-request/2", "stale")]) });
    await screen.findByText("Step 1 of 3");
    expect(screen.queryByTestId("stale-note")).toBeNull();
  });

  it("follows a step link in the URL", async () => {
    location.hash = pathHref("follow-request", 0);
    render(Route, { api: fakeApi() });
    await screen.findByText("Step 1 of 3");
    location.hash = pathHref("follow-request", 2);
    await screen.findByText("Step 3 of 3");
  });

  it("opens a change-prep reading list the server cannot build, from sessionStorage", async () => {
    const reading = { id: "task:store_memorystore_get", kind: "task", title: "Before changing .get()", steps: [{ ...view.path.steps[0]!, id: "task:x/1", title: "The contract" }], problems: [] };
    sessionStorage.setItem(`cairn.path.${reading.id}`, JSON.stringify(reading));
    const api = fakeApi({ path: vi.fn(async () => { throw new Error("not found"); }), node: vi.fn(async () => view.nodes[0] as never) });
    location.hash = pathHref(reading.id);
    render(Route, { api });
    await screen.findByText("Step 1 of 1");
    expect(await screen.findByText("fn main()")).toBeInTheDocument();
    expect(api.node).toHaveBeenCalledWith("main_main");
  });

  it("opens a change/ reading list without asking the server, and records no progress for it (#131)", async () => {
    const reading = { id: "change/store_memorystore_get", kind: "task", title: "Before changing .get()", steps: [{ ...view.path.steps[0]!, id: "change/store_memorystore_get/0", title: "The contract" }, { ...view.path.steps[0]!, id: "change/store_memorystore_get/1", title: "Callers" }], problems: [] };
    sessionStorage.setItem(`cairn.path.${reading.id}`, JSON.stringify(reading));
    const api = fakeApi({ path: vi.fn(async () => { throw new Error("not found"); }), node: vi.fn(async () => view.nodes[0] as never) });
    location.hash = pathHref(reading.id);
    render(Route, { api });
    await screen.findByText("Step 1 of 2");
    await key("n");
    await screen.findByText("Step 2 of 2");
    expect(api.path).not.toHaveBeenCalled();
    expect(api.markRead).not.toHaveBeenCalled();
  });

  it("still records progress for a path the server serves", async () => {
    const api = fakeApi();
    location.hash = pathHref("follow-request");
    render(Route, { api });
    await screen.findByText("Step 1 of 3");
    expect(api.markRead).toHaveBeenCalled();
  });

  it("opens a handed path from history.state", async () => {
    const reading = { path: { id: "task:y", kind: "task", title: "Reading", steps: [view.path.steps[0]!], problems: [] }, nodes: view.nodes };
    history.replaceState({ cairnPath: reading }, "", pathHref("task:y"));
    render(Route, { api: fakeApi({ path: vi.fn(async () => { throw new Error("not found"); }) }) });
    await screen.findByText("Step 1 of 1");
  });

  it("says so when the path cannot be opened", async () => {
    location.hash = pathHref("nope");
    render(Route, { api: fakeApi({ path: async () => { throw new Error("path nope not found"); } }) });
    expect(await screen.findByRole("alert")).toHaveTextContent("path nope not found");
  });
});

describe("plans", () => {
  const planApi = (over: Partial<PathsApi> = {}, rows: Progress[] = []) =>
    fakeApi({ paths: async () => plan as never, path: async () => planView as never, ...over }, rows);

  it("lists plans under From your team, above the generated paths, with problems counted", async () => {
    location.hash = "#/paths";
    render(Route, { api: planApi({}, [row("plan:onboarding/welcome", "read")]) });
    const link = await screen.findByRole("link", { name: /Backend onboarding/ });
    expect(link).toHaveTextContent("6 steps");
    expect(link).toHaveTextContent("1 of 6 read");
    expect(link).toHaveTextContent("3 problems");
    // A problem about the plan as a whole shows on its row.
    expect(screen.getByText(/No area deep dive was found for src\/cache.rs/).closest("li")).toBe(link.closest("li"));
    const heading = screen.getByRole("heading", { name: "From your team" });
    const generated = screen.getByRole("link", { name: /Orientation/ });
    expect(heading.compareDocumentPosition(link) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(link.compareDocumentPosition(generated) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("shows a plan with no steps as a message, not a link", async () => {
    location.hash = "#/paths";
    render(Route, { api: planApi() });
    expect(await screen.findByText("Line 7: unknown key.")).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: /release/ })).toBeNull();
  });

  it("names core abstractions by its kind", async () => {
    location.hash = "#/paths";
    const l = { paths: [{ ...list.paths[0]!, kind: "core_abstractions" }] };
    render(Route, { api: fakeApi({ paths: async () => l as never }) });
    expect(await screen.findByText(/Core abstractions ·/)).toBeInTheDocument();
  });

  it("shows a note as text, and a problem as a notice", async () => {
    location.hash = pathHref("plan:onboarding", 4);
    const html = structuredClone(planView) as { path: { steps: { note: string | null }[] } };
    html.path.steps[4]!.note = "Read <b>this</b> first";
    const { container } = render(Route, { api: planApi({ path: async () => html as never }) });
    await screen.findByText("Step 5 of 6");
    expect(screen.getByRole("region", { name: "From your team" })).toHaveTextContent("Read <b>this</b> first");
    expect(container.querySelector("b")).toBeNull();
    expect(screen.getByTestId("step-problem")).toHaveTextContent("written for an earlier version");
    // The problem about the whole plan stands above the step list.
    expect(screen.getByTestId("plan-problem")).toHaveTextContent("src/cache.rs");
  });

  it("shows a missing target as a notice on its step", async () => {
    location.hash = pathHref("plan:onboarding", 5);
    render(Route, { api: planApi() });
    await screen.findByText("Step 6 of 6");
    expect(screen.getByTestId("step-problem")).toHaveTextContent("Router.dispatch");
  });

  it("shows a note-only step alone: no source, no narration, read, no number", async () => {
    const fetch = narration(notNarrated);
    const api = planApi();
    location.hash = pathHref("plan:onboarding", 0);
    render(Route, { api });
    await screen.findByText("Step 1 of 6");
    expect(screen.getByRole("region", { name: "From your team" })).toHaveTextContent("about half an hour");
    await waitFor(() => expect(api.markRead).toHaveBeenCalledWith("plan:onboarding/welcome"));
    expect(api.source).not.toHaveBeenCalled();
    expect(fetch.mock.calls.some((c) => String((c as unknown as [URL])[0]).includes("narration"))).toBe(false);
    const steps = screen.getByRole("navigation", { name: /Steps of/ });
    expect(steps).toHaveTextContent("Welcome");
    expect(steps).not.toHaveTextContent("1. Welcome");
    expect(steps).toHaveTextContent("2. Execution starts in main");
  });

  it("keeps the number and the code of a generated step with no source of its own", async () => {
    location.hash = pathHref("orientation", 0);
    const orientation = plan.paths.find((p) => p.id === "orientation")!;
    const api = planApi({ path: async () => ({ path: orientation, nodes: planView.nodes }) as never });
    render(Route, { api });
    await screen.findByText("Step 1 of 2");
    expect(screen.getByRole("navigation", { name: /Steps of/ })).toHaveTextContent("1. server and router");
    expect(await screen.findByText("Picks the store call that answers a request.")).toBeInTheDocument();
  });
});
