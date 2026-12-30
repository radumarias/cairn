import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import atlas from "../../../../fixtures/api/getAtlas.json";
import written from "../../../../fixtures/api/getTrail.written.json";
import blank from "../../../../fixtures/api/getTrailProgress.json";
import type { Trail } from "../../lib/atlas/codebase";
import { loader } from "../../lib/atlas/load.svelte";
import { session } from "../../lib/atlas/session.svelte";
import { sized } from "../../lib/atlas/testing";
import Route from "./Route.svelte";

const SOURCE = Array.from({ length: 30 }, (_, i) => `line ${i + 1}`).join("\n");
let trail: Trail;
let unsize: () => void;

beforeEach(() => {
  trail = structuredClone(written) as Trail;
  loader.codebase = null;
  session.flowWay = {};
  vi.stubGlobal(
    "fetch",
    vi.fn(async (u: URL | string) => {
      const { pathname } = new URL(String(u), "http://x");
      const body = pathname.endsWith("/atlas")
        ? atlas
        : pathname.endsWith("/trail/progress")
          ? blank
          : pathname.endsWith("/trail")
            ? trail
            : pathname.endsWith("/ideas")
              ? { file: "x", marks: [] }
              : { file: "x", span: { start: 1, end: 30 }, total_lines: 30, text: SOURCE };
      return new Response(JSON.stringify(body));
    }),
  );
  unsize = sized(900, 700);
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  unsize();
  history.replaceState(null, "", "#");
});

async function open(hash = "#/flows") {
  history.replaceState(null, "", hash);
  const r = render(Route);
  await screen.findByRole("heading", { level: 1, name: "What happens when…" });
  return r;
}
/** jsdom tells of a new address later: the page hears it now. */
async function follow() {
  await fireEvent(window, new HashChangeEvent("hashchange"));
}
async function click(e: Element) {
  await fireEvent.click(e);
  await follow();
}
async function press(key: string, target: Element = document.body) {
  await fireEvent.keyDown(target, { key });
  await follow();
}
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const crumb = () => screen.getByText(/^Step \d+ of \d+/).textContent;
const step = () => document.querySelector(".card h1")!.textContent;
const code = () => document.querySelector(".codebox");

describe("Flows", () => {
  it("shows the first of many flows, and finds the others by their words", async () => {
    const [first] = trail.flows;
    for (let i = 0; i < 40; i++) trail.flows.push({ ...structuredClone(first!), id: `more-${i}`, title: `Flow ${i}`, ask: `What happens when message ${i} is sent?` });
    await open("#/flows/more-30");
    const flows = () => within(screen.getByRole("navigation", { name: "Flows" })).queryAllByRole("link");
    // The one that is open is among them, wherever it stands.
    expect(flows()).toHaveLength(13);
    expect(flows().at(-1)).toHaveAttribute("aria-current", "true");
    const find = screen.getByRole("searchbox", { name: "Find a flow" });
    await fireEvent.input(find, { target: { value: "sent MESSAGE 2" } });
    expect(flows()).toHaveLength(13);
    await fireEvent.input(find, { target: { value: "nothing like it" } });
    expect(flows()).toHaveLength(0);
    expect(screen.getByText("No flow matches.")).toBeInTheDocument();
    await fireEvent.input(find, { target: { value: "" } });
    await fireEvent.click(button("Show all 42 flows"));
    expect(flows()).toHaveLength(42);
    await fireEvent.click(button("Show fewer"));
    expect(flows()).toHaveLength(13);
  });

  it("lists what the program does and where each flow comes from", async () => {
    await open();
    expect(screen.getByText("One thing pebble does, told from start to end, and one read from the calls in the graph.")).toBeInTheDocument();
    const flows = within(screen.getByRole("navigation", { name: "Flows" })).getAllByRole("link");
    expect(flows.map((a) => a.textContent)).toEqual(["Somebody asks for a value?3 steps, 2 ways it can go", "main runs?5 steps, from the graph"]);
    expect(flows[0]).toHaveAttribute("aria-current", "true");
    expect(screen.queryByRole("searchbox", { name: "Find a flow" })).not.toBeInTheDocument();
    history.replaceState(null, "", flows[1]!.getAttribute("href"));
    await follow();
    // Nobody divided this one: its stretches are the layers it passes.
    expect(crumb()).toBe("Step 1 of 5: server and router");
    expect(screen.queryByRole("heading", { name: "The ways it can go, side by side" })).not.toBeInTheDocument();
  });

  it("goes through the steps with the buttons, the drawing and the arrow keys", async () => {
    await open();
    expect([crumb(), step()]).toEqual(["Step 1 of 3: Getting in", "The line is parsed"]);
    expect(button("Back")).toBeDisabled();
    await click(button("Next"));
    expect([crumb(), step(), location.hash]).toEqual(["Step 2 of 3: Finding it", "The store is asked", "#/flows/answer/2"]);
    await press("ArrowRight");
    expect(step()).toBe("The value goes back");
    expect(button("Next")).toBeDisabled();
    await press("ArrowRight");
    expect(crumb()).toMatch(/^Step 3/);
    await press("ArrowLeft");
    expect(crumb()).toMatch(/^Step 2/);
    await click(screen.getByRole("button", { name: /^Step 1\b/ }));
    expect(crumb()).toMatch(/^Step 1/);
  });

  it("plays to the end, and stops when the reader takes over", async () => {
    await open();
    vi.useFakeTimers();
    await fireEvent.click(button("Play"));
    await vi.advanceTimersByTimeAsync(1700);
    await follow();
    expect(crumb()).toMatch(/^Step 2/);
    await press("ArrowLeft");
    expect(crumb()).toMatch(/^Step 1/);
    await vi.advanceTimersByTimeAsync(5000);
    await follow();
    expect(crumb()).toMatch(/^Step 1/);
    expect(button("Play")).toBeInTheDocument();
  });

  it("plays from the start again when the last step is shown", async () => {
    await open("#/flows/answer/3");
    vi.useFakeTimers();
    await fireEvent.click(button("Play"));
    await follow();
    expect(crumb()).toMatch(/^Step 1/);
    expect(button("Pause")).toBeInTheDocument();
    for (const n of [2, 3]) {
      await vi.advanceTimersByTimeAsync(1700);
      await follow();
      expect(crumb()).toMatch(new RegExp(`^Step ${n}`));
    }
    expect(button("Play")).toBeInTheDocument();
  });

  it("starts another way where it parts from this one, and compares them", async () => {
    await open();
    const ways = screen.getByRole("heading", { name: "The ways it can go, side by side" }).parentElement!;
    expect(within(ways).getAllByRole("row").map((r) => [...r.children].map((c) => c.textContent!.trim()))).toEqual([
      ["", "The name exists", "The name is not there"],
      ["When?", "Somebody stored it before.", "Nobody stored it."],
      ["How many steps?", "3", "3, the first 2 are the same"],
      ["What does the client see?", "The value", "An empty answer"],
    ]);
    expect(screen.getByText("Somebody stored it before")).toBeInTheDocument();
    await click(within(ways).getByRole("button", { name: "The name is not there" }));
    expect([crumb(), step()]).toEqual(["Step 3 of 3: Finding it", "There is no value"]);
    expect(screen.getByText("Nobody stored it")).toBeInTheDocument();
    await click(within(screen.getByRole("group", { name: "How it goes" })).getByRole("button", { name: "The name exists" }));
    expect(step()).toBe("The value goes back");
  });

  it("shows the code of a step, of any row and of a job, and goes back to the drawing", async () => {
    await open();
    await click(document.querySelector(".card .link")!);
    await waitFor(() => expect(code()).toHaveTextContent("line 18"));
    await press("Escape");
    expect(code()).toBeNull();

    const table = screen.getByRole("heading", { name: "Every step" }).parentElement!;
    await click(within(table).getByRole("button", { name: "store.rs:17" }));
    expect(crumb()).toMatch(/^Step 3/);
    expect(code()).not.toBeNull();
    // The code goes with its step.
    await press("ArrowLeft");
    expect(code()).toBeNull();

    const job = screen.getByRole("heading", { name: "Answering" }).parentElement!;
    expect(job).toHaveTextContent("One line, one answer.");
    expect(within(job).getAllByRole("link").map((a) => a.getAttribute("href"))).toEqual(["#/flows/answer/1", "#/flows/answer/2"]);
    await click(within(job).getByRole("button", { name: "route" }));
    expect(crumb()).toMatch(/^Step 2/);
    await waitFor(() => expect(code()).toHaveTextContent("line 13"));
    await click(button("Back to the drawing"));
    expect(code()).toBeNull();
  });

  it("shows the step of a job in the usual way of its flow, whatever way was chosen", async () => {
    await open();
    await click(within(screen.getByRole("group", { name: "How it goes" })).getByRole("button", { name: "The name is not there" }));
    expect([crumb(), step()]).toEqual(["Step 3 of 3: Finding it", "There is no value"]);
    // The address is the one that is shown already.
    const job = screen.getByRole("heading", { name: "Keeping" }).parentElement!;
    const link = within(job).getByRole("link", { name: /The value goes back/ });
    expect(link).toHaveAttribute("href", location.hash);
    await click(link);
    expect(step()).toBe("The value goes back");
  });

  it("opens the step that the address names, and the first flow for a name it does not know", async () => {
    await open("#/flows/g-request-flow/4");
    expect(crumb()).toBe("Step 4 of 5: server and router");
    history.replaceState(null, "", "#/flows/gone/9");
    await follow();
    expect(crumb()).toBe("Step 3 of 3: Finding it");
  });

  it("shows a way that goes through one step twice, and a question that a row asks already", async () => {
    const flow = trail.flows[0]!;
    flow.ways[0]!.steps = ["parse", "look", "parse", "back"];
    flow.ways[0]!.when = ["It is slow", "It is slow"];
    flow.comparisons = [{ question: "How many steps?", answers: ["Four", "Three"] }];
    await open("#/flows/answer/3");
    expect([crumb(), step()]).toEqual(["Step 3 of 4: Getting in", "The line is parsed"]);
    expect(screen.getAllByText("It is slow")).toHaveLength(2);
    expect(screen.getAllByRole("rowheader", { name: "How many steps?" })).toHaveLength(2);
    const table = screen.getByRole("heading", { name: "Every step" }).parentElement!;
    expect(within(table).getAllByRole("link", { name: "The line is parsed" }).map((a) => a.getAttribute("href"))).toEqual(["#/flows/answer/1", "#/flows/answer/3"]);
  });

  it("says why there is no flow and what would make one", async () => {
    trail.flows = [];
    trail.purposes = [];
    await open();
    expect(screen.getByText("There is no flow to show for pebble yet.")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Where a flow comes from" })).toBeInTheDocument();
    expect(screen.getByText(/It has found none here/)).toBeInTheDocument();
    expect(screen.getByText(/A flow can also be written down/)).toHaveTextContent(".cairn/trail/");
    expect(screen.getByText("cairn trail write")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Explore the map" })).toHaveAttribute("href", "#/atlas");
    expect(screen.queryByText(/^Step/)).not.toBeInTheDocument();
  });
});
