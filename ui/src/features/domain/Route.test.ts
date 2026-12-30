import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import ready from "../../../../fixtures/api/getDomains.json?raw";
import noAgent from "../../../../fixtures/api/getDomains.no-agent.json?raw";
import stale from "../../../../fixtures/api/getDomains.stale.json?raw";
import repo from "../../../../fixtures/api/getRepo.json?raw";
import { Workspace } from "../../lib/workspace";
import { domains } from "./domains.svelte";
import type { DomainView } from "./model";
import Route from "./Route.svelte";
import Harness from "./Switch.harness.svelte";

let body = ready;
beforeEach(() => {
  domains.reset();
  body = ready;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: URL) => new Response(String(url).includes("/api/repo") ? repo : body, { status: 200 })),
  );
});
afterEach(() => vi.unstubAllGlobals());

describe("Domain view", () => {
  it("shows each domain as a card whose code chips open the nodes they cite", async () => {
    render(Route);
    const card = (await screen.findByText("Requests")).closest("article")!;
    expect(card).toHaveTextContent("Reads a request line and decides what it asks for.");
    expect(card).toHaveTextContent("agent");
    const chips = within(within(card).getByRole("list", { name: "Code in Requests" })).getAllByRole("link");
    expect(chips.map((a) => a.textContent)).toEqual(["Router<S>", "handle()", "run()"]);
    expect(chips[0]).toHaveAttribute("href", "#/node?id=router_router");
    expect(chips[0]).toHaveAttribute("title", "src/router.rs:5");
    expect(card).toHaveTextContent("3 steps · 2 flows");
    expect(screen.getByText("Built by a local agent")).toBeInTheDocument();
    expect(document.querySelectorAll("path.edge")).toHaveLength(1);
    expect(document.querySelector("text.count")?.textContent).toBe("2 flows");
  });

  it("holds up with many domains and flows: arrows when they are asked for, and flows found by their words", async () => {
    const view = JSON.parse(ready) as DomainView;
    const [d] = view.domains;
    const [f] = view.flows;
    for (let i = 0; i < 60; i++) {
      view.domains.push({ ...d!, id: `d${i}`, name: `Area ${i}` });
      view.flows.push({ ...f!, id: `f${i}`, name: `Send message ${i}`, steps: [f!.steps[0]!, { ...f!.steps[0]!, within: `d${i}` }] });
    }
    body = JSON.stringify(view);
    render(Route);
    const list = () => document.querySelectorAll("[data-flow]");
    await screen.findByText("Area 59");
    expect(list()).toHaveLength(view.flows.length);
    expect(document.querySelectorAll("path.edge")).toHaveLength(0);
    await fireEvent.input(screen.getByRole("searchbox", { name: "Find a flow" }), { target: { value: "message AREA 7" } });
    expect([...list()].map((b) => b.getAttribute("data-flow"))).toEqual(["f7", "f17", "f27", "f37", "f47", "f57"]);
    await fireEvent.click(list()[0]!);
    expect(document.querySelectorAll("path.edge.on")).toHaveLength(1);
    // With so few that there is no search any more, all are there.
    await fireEvent.click(screen.getByRole("button", { name: "← Back to flows" }));
    body = ready;
    await domains.load();
    await waitFor(() => expect(list()).toHaveLength(JSON.parse(ready).flows.length));
  });

  it("opens a flow in the panel, and Back to flows returns to it in the list", async () => {
    render(Route);
    const flow = await screen.findByRole("button", { name: /Answer a read/ });
    expect(flow).toHaveTextContent("Requests → Storage");
    await fireEvent.click(flow);
    expect(screen.queryByRole("button", { name: /Store a value/ })).toBeNull();
    expect(screen.getByRole("heading", { name: "Answer a read" })).toBeInTheDocument();
    const steps = within(screen.getByRole("list", { name: "Steps of Answer a read" })).getAllByRole("listitem");
    expect(steps).toHaveLength(3);
    expect(steps[0]).toHaveTextContent("A line arrives on standard input");
    expect(steps[2]).toHaveTextContent("into Storage");
    expect(steps[1]).not.toHaveTextContent("into");
    expect(within(steps[2]!).getByRole("link")).toHaveAttribute("href", "#/node?id=store_memorystore_get");
    const back = screen.getByRole("button", { name: "← Back to flows" });
    await waitFor(() => expect(back).toHaveFocus());
    await fireEvent.click(back);
    expect(screen.queryByRole("list", { name: /Steps of/ })).toBeNull();
    await waitFor(() => expect(screen.getByRole("button", { name: /Answer a read/ })).toHaveFocus());
  });

  it("steps through the open flow, marking the step in the panel and its domain and move on the map", async () => {
    render(Route);
    await fireEvent.click(await screen.findByRole("button", { name: /Answer a read/ }));
    const list = screen.getByRole("list", { name: "Steps of Answer a read" });
    const current = () => list.querySelector('li[aria-current="step"]');
    const here = () => document.querySelector('article[aria-current="step"]')?.getAttribute("data-domain");
    expect(screen.getByText("Step 1 of 3")).toBeInTheDocument();
    expect(current()).toHaveTextContent("A line arrives on standard input");
    expect(here()).toBe("domain:requests");
    expect(screen.getByRole("button", { name: "← Previous" })).toBeDisabled();
    // The map numbers the flow's move between domains as the panel numbers its steps.
    expect([...document.querySelectorAll(".hop text")].map((t) => t.textContent)).toEqual(["3"]);
    expect(document.querySelector("path.edge.cur")).toBeNull();

    await fireEvent.click(screen.getByRole("button", { name: "Next →" }));
    await fireEvent.keyDown(screen.getByRole("button", { name: "Next →" }), { key: "ArrowRight" });
    expect(screen.getByText("Step 3 of 3")).toBeInTheDocument();
    expect(current()).toHaveTextContent("into Storage");
    expect(here()).toBe("domain:storage");
    expect(document.querySelector("article.from")?.getAttribute("data-domain")).toBe("domain:requests");
    expect(document.querySelector("path.edge.cur")).not.toBeNull();
    expect(document.querySelector(".hop.cur text")?.textContent).toBe("3");
    expect(screen.getByRole("button", { name: "Next →" })).toBeDisabled();

    // A step's number on a card, or a step in the panel, goes to it.
    await fireEvent.click(within(screen.getByRole("group", { name: "Steps in Requests" })).getByRole("button", { name: "2" }));
    expect(screen.getByText("Step 2 of 3")).toBeInTheDocument();
    expect(document.querySelector("path.edge.cur")).toBeNull();
    await fireEvent.click(within(list).getAllByRole("button")[0]!);
    expect(screen.getByText("Step 1 of 3")).toBeInTheDocument();
    // A card's name goes to the flow's next step in that domain.
    await fireEvent.click(screen.getByRole("button", { name: /^Storage/ }));
    expect(here()).toBe("domain:storage");
    await fireEvent.keyDown(screen.getByRole("button", { name: "← Previous" }), { key: "Escape" });
    expect(screen.queryByRole("list", { name: /Steps of/ })).toBeNull();
    expect(document.querySelector(".hop")).toBeNull();
  });

  it("keeps focus in the panel when Next is pressed to the end of the flow", async () => {
    render(Route);
    await fireEvent.click(await screen.findByRole("button", { name: /Answer a read/ }));
    await waitFor(() => expect(screen.getByRole("button", { name: "← Back to flows" })).toHaveFocus());
    const next = screen.getByRole("button", { name: "Next →" });
    next.focus();
    await fireEvent.keyDown(next, { key: "ArrowRight" });
    await fireEvent.keyDown(next, { key: "ArrowRight" });
    expect(screen.getByText("Step 3 of 3")).toBeInTheDocument();
    expect(next).toBeDisabled();
    await waitFor(() => expect(screen.getByRole("button", { name: "← Previous" })).toHaveFocus());
  });

  it("keeps the open flow, its step and the focus when a new graph draws the view again", async () => {
    // The shell renders the view under `{#key live.version}`: a refresh makes a new one.
    const first = render(Route);
    await fireEvent.click(await screen.findByRole("button", { name: /Answer a read/ }));
    await fireEvent.click(screen.getByRole("button", { name: "Next →" }));
    expect(screen.getByText("Step 2 of 3")).toBeInTheDocument();
    first.unmount();
    render(Route);
    expect(await screen.findByText("Step 2 of 3")).toBeInTheDocument();
    const list = screen.getByRole("list", { name: "Steps of Answer a read" });
    await waitFor(() => expect(within(list).getAllByRole("button")[1]).toHaveFocus());
    await fireEvent.click(screen.getByRole("button", { name: "← Back to flows" }));
    expect(screen.getByRole("button", { name: /Store a value/ })).toBeInTheDocument();
  });

  /** The kept view as a new graph would give it, changed by `edit`. */
  async function refreshed(edit: (v: DomainView) => void) {
    const v = JSON.parse(ready) as DomainView;
    edit(v);
    body = JSON.stringify(v);
    await domains.load();
  }
  const read = (v: DomainView) => v.flows.find((f) => f.name === "Answer a read")!;

  it("shows the list when the open flow is gone, and does not open it again when it comes back", async () => {
    const first = render(Route);
    await fireEvent.click(await screen.findByRole("button", { name: /Answer a read/ }));
    first.unmount();
    render(Route);
    await refreshed((v) => (v.flows = v.flows.filter((f) => f.name !== "Answer a read")));
    expect(await screen.findByRole("button", { name: /Store a value/ })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "← Back to flows" })).toBeNull();
    await refreshed(() => {});
    expect(await screen.findByRole("button", { name: /Answer a read/ })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "← Back to flows" })).toBeNull();
  });

  it("stays on the step that is read when a step before it is dropped", async () => {
    render(Route);
    await fireEvent.click(await screen.findByRole("button", { name: /Answer a read/ }));
    await fireEvent.click(screen.getByRole("button", { name: "Next →" }));
    const text = () => document.querySelector('.steps li[aria-current="step"] .text')?.textContent;
    const reading = text();
    await refreshed((v) => read(v).steps.shift());
    expect(await screen.findByText("Step 1 of 2")).toBeInTheDocument();
    expect(text()).toBe(reading);
    // The step itself is dropped: the one that took its place, inside the flow.
    await refreshed((v) => read(v).steps.splice(1));
    expect(await screen.findByText("Step 1 of 1")).toBeInTheDocument();
  });

  it("goes to the step that follows when the one that is read is dropped with some before it", async () => {
    const steps = ["a", "b", "c", "d", "e", "f"].map((text) => ({ text, within: "domain:requests", cites: ["server_run"] }));
    await refreshed((v) => (read(v).steps = steps));
    render(Route);
    await fireEvent.click(await screen.findByRole("button", { name: /Answer a read/ }));
    await fireEvent.click(screen.getByRole("button", { name: "d" }));
    await refreshed((v) => (read(v).steps = steps.filter((s) => "cef".includes(s.text))));
    expect(await screen.findByText("Step 2 of 3")).toBeInTheDocument();
    expect(document.querySelector('.steps li[aria-current="step"] .text')?.textContent).toBe("e");
    // Nothing follows: the last one before it.
    await refreshed((v) => (read(v).steps = steps.filter((s) => s.text === "c")));
    expect(await screen.findByText("Step 1 of 1")).toBeInTheDocument();
  });

  it("keeps the focus on the step that is read when a new view moves it", async () => {
    const first = render(Route);
    await fireEvent.click(await screen.findByRole("button", { name: /Answer a read/ }));
    await fireEvent.click(screen.getByRole("button", { name: "Next →" }));
    await fireEvent.click(screen.getByRole("button", { name: "Next →" }));
    first.unmount();
    // The view is drawn from the old answer first, and the new one comes after.
    render(Route);
    const current = () => document.querySelector<HTMLElement>('.steps li[aria-current="step"] .text');
    await waitFor(() => expect(current()).toHaveFocus());
    await refreshed((v) => read(v).steps.shift());
    expect(await screen.findByText("Step 2 of 2")).toBeInTheDocument();
    await waitFor(() => expect(current()).toHaveFocus());
  });

  it("tells the same words twice in a flow apart by their order", async () => {
    const steps = ["p", "q", "x", "r", "x"].map((text) => ({ text, within: "domain:requests", cites: ["server_run"] }));
    await refreshed((v) => (read(v).steps = steps));
    render(Route);
    await fireEvent.click(await screen.findByRole("button", { name: /Answer a read/ }));
    await fireEvent.click(screen.getAllByRole("button", { name: "x" })[0]!);
    expect(screen.getByText("Step 3 of 5")).toBeInTheDocument();
    await refreshed((v) => (read(v).steps = steps.slice(2)));
    expect(await screen.findByText("Step 1 of 3")).toBeInTheDocument();
  });

  it("closes the flow when a view that was built again gives its id to another", async () => {
    render(Route);
    await fireEvent.click(await screen.findByRole("button", { name: /Answer a read/ }));
    await refreshed((v) => (read(v).name = "Another flow"));
    expect(await screen.findByRole("button", { name: /Another flow/ })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "← Back to flows" })).toBeNull();
  });

  it("takes the focus after a new graph only when the panel had it", async () => {
    const first = render(Route);
    await fireEvent.click(await screen.findByRole("button", { name: /Answer a read/ }));
    const back = screen.getByRole("button", { name: "← Back to flows" });
    await waitFor(() => expect(back).toHaveFocus());
    back.blur();
    await tick();
    first.unmount();
    render(Route);
    expect(await screen.findByText("Step 1 of 3")).toBeInTheDocument();
    await tick();
    expect(document.body).toHaveFocus();
  });

  it("goes back to the place in the list after a new graph", async () => {
    const first = render(Route);
    const flow = await screen.findByRole("button", { name: /Answer a read/ });
    screen.getByRole("complementary", { name: "Flows" }).scrollTop = 240;
    await fireEvent.click(flow);
    first.unmount();
    render(Route);
    await fireEvent.click(await screen.findByRole("button", { name: "← Back to flows" }));
    await waitFor(() => expect(screen.getByRole("complementary", { name: "Flows" }).scrollTop).toBe(240));
  });

  it("brings the current step's card into view again when the cards are laid out anew", async () => {
    const shown: (string | null)[] = [];
    const scroll = vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
      shown.push(this.getAttribute("data-domain"));
    });
    try {
      render(Route);
      await fireEvent.click(await screen.findByRole("button", { name: /Answer a read/ }));
      await waitFor(() => expect(shown).toContain("domain:requests"));
      shown.length = 0;
      await refreshed((v) => v.domains.reverse());
      await waitFor(() => expect(shown).toContain("domain:requests"));
    } finally {
      scroll.mockRestore();
    }
  });

  it("shows each step's citation as its file and line, without a hover", async () => {
    render(Route);
    await fireEvent.click(await screen.findByRole("button", { name: /Answer a read/ }));
    const steps = within(screen.getByRole("list", { name: "Steps of Answer a read" })).getAllByRole("listitem");
    const at = [...document.querySelectorAll(".steps .cites .at")].map((e) => e.textContent);
    expect(at).toEqual(["src/server.rs:8", "src/server.rs:18", "src/router.rs:13", "src/store.rs:17"]);
    expect(steps[0]).toHaveTextContent("src/server.rs:8");
  });

  it("says so when a cited node has a file but no line", async () => {
    const view = JSON.parse(ready);
    for (const n of view.nodes) if (n.id === "server_run") delete n.span;
    body = JSON.stringify(view);
    render(Route);
    await fireEvent.click(await screen.findByRole("button", { name: /Answer a read/ }));
    expect(document.querySelector(".steps .cites .at")?.textContent).toBe("src/server.rs (no line)");
  });

  it("marks the node the workspace has selected wherever it is cited", async () => {
    const ws = new Workspace({ view: "domain" });
    ws.select("router_router_route");
    render(Route, { workspace: ws });
    await fireEvent.click(await screen.findByRole("button", { name: /Store a value/ }));
    const marked = document.querySelectorAll('a[aria-current="true"]');
    expect(marked).toHaveLength(1);
    expect(marked[0]).toHaveAttribute("href", "#/node?id=router_router_route");
  });

  it("says when the view was built for an earlier graph", async () => {
    body = stale;
    render(Route);
    expect(await screen.findByText("Built for an earlier graph")).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("The code changed since this view was built");
  });

  it("without an agent says why and offers what the graph alone shows", async () => {
    body = noAgent;
    render(Route);
    expect(await screen.findByText("The domain view needs a local agent")).toBeInTheDocument();
    expect(screen.getByText(/built by a local agent, and none has built one/)).toBeInTheDocument();
    const areas = await screen.findByRole("list", { name: "Areas" });
    const first = within(areas).getAllByRole("link")[0]!;
    expect(first).toHaveTextContent("server and router");
    expect(first).toHaveAttribute("href", "#/explore?in=area%3Aserving");
    expect(screen.getByText("Where execution starts")).toBeInTheDocument();
    expect(document.querySelector("article")).toBeNull();
  });

  it("text from the agent is shown as text, never as HTML", async () => {
    const v = JSON.parse(ready);
    v.domains[0].name = "<img src=x onerror=alert(1)>";
    body = JSON.stringify(v);
    render(Route);
    expect(await screen.findByText("<img src=x onerror=alert(1)>")).toBeInTheDocument();
    expect(document.querySelector("article img")).toBeNull();
  });
});

describe("Domain view when the server does not answer", () => {
  it("asks once per graph version, says why, and asks again only on demand", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: URL) =>
        String(url).includes("/api/repo")
          ? new Response(repo, { status: 200 })
          : new Response(JSON.stringify({ code: "internal", message: "boom" }), { status: 500 }),
      ),
    );
    render(Route);
    expect(await screen.findByText("The domain view could not be loaded")).toBeInTheDocument();
    expect(screen.getByText("The domain view could not be loaded: boom")).toBeInTheDocument();
    await new Promise((r) => setTimeout(r, 50));
    const asked = () => vi.mocked(fetch).mock.calls.filter((c) => String(c[0]).includes("/api/domains")).length;
    expect(asked()).toBe(1);
    await fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(asked()).toBe(2));
  });

  it("a kept view with nothing left says it no longer matches the code", async () => {
    body = JSON.stringify({ status: "stale", domains: [], flows: [], nodes: [] });
    render(Route);
    expect(await screen.findByText("The domain view no longer matches the code")).toBeInTheDocument();
    expect(screen.getByText(/everything it cited is gone/)).toBeInTheDocument();
  });
});

describe("Structure / Domain switch", () => {
  it("is disabled with a one-line reason when no agent built the view", async () => {
    body = noAgent;
    const ws = new Workspace({ view: "explore" });
    render(Harness, { ws });
    const domain = screen.getByRole("radio", { name: /Domain/ });
    await waitFor(() => expect(domain).toHaveAttribute("aria-disabled", "true"));
    expect(screen.getByRole("radio", { name: "Structure" })).toHaveAttribute("aria-checked", "true");
    const reason = screen.getByRole("tooltip");
    expect(domain).toHaveAttribute("aria-describedby", reason.id);
    expect(reason.textContent).toMatch(/^No domain view yet: it is built by a local agent/);
    location.hash = "#/explore";
    await fireEvent.click(domain);
    expect(location.hash).toBe("#/explore");
  });

  it("checks neither side on a view that is neither", async () => {
    const ws = new Workspace({ view: "map" });
    render(Harness, { ws });
    await waitFor(() => expect(screen.getByRole("radio", { name: /Domain/ })).not.toHaveAttribute("aria-disabled"));
    for (const r of screen.getAllByRole("radio")) expect(r).toHaveAttribute("aria-checked", "false");
    expect(screen.getByRole("radio", { name: "Structure" })).toHaveAttribute("tabindex", "0");
  });

  it("opens the Domain view when there is one", async () => {
    const ws = new Workspace({ view: "explore" });
    render(Harness, { ws });
    const domain = screen.getByRole("radio", { name: /Domain/ });
    await waitFor(() => expect(domain).not.toHaveAttribute("aria-disabled"));
    expect(screen.queryByRole("tooltip")).toBeNull();
    await fireEvent.click(domain);
    expect(location.hash).toBe("#/domain");
    ws.setView("domain");
    await fireEvent.keyDown(domain, { key: "ArrowLeft" });
    expect(location.hash).toBe("#/explore");
  });

  it("goes back to the level the reader left on the card canvas", async () => {
    location.hash = "#/explore?in=area%3Aserving";
    const ws = new Workspace({ view: "explore" });
    render(Harness, { ws });
    const domain = screen.getByRole("radio", { name: /Domain/ });
    await waitFor(() => expect(domain).not.toHaveAttribute("aria-disabled"));
    await fireEvent.click(domain);
    ws.setView("domain");
    await fireEvent.click(screen.getByRole("radio", { name: "Structure" }));
    expect(location.hash).toBe("#/explore?in=area%3Aserving");
  });
});
