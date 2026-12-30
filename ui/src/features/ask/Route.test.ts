import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import answered from "../../../../fixtures/api/askQuestion.json?raw";
import noAgent from "../../../../fixtures/api/askQuestion.no-agent.json?raw";
import notInGraph from "../../../../fixtures/api/askQuestion.not-in-graph.json?raw";
import source from "../../../../fixtures/api/getSource.json?raw";
import agents from "../../../../fixtures/api/listAgents.json?raw";
import { Workspace } from "../../lib/workspace";
import { canvasHooks } from "../canvas/hooks.svelte";
import { conversation } from "./conversation";
import Route from "./Route.svelte";
import Host from "./testHost.svelte";

let sent: Record<string, unknown>[];
let ask: string;
beforeEach(() => {
  sent = [];
  ask = answered;
  vi.stubGlobal("fetch", vi.fn(async (u: URL, init?: RequestInit) => {
    const name = u.pathname.split("/").pop();
    if (name !== "ask") return new Response(name === "source" ? source : agents);
    sent.push(JSON.parse(String(init!.body)));
    return new Response(ask);
  }));
});
afterEach(() => {
  conversation.clear();
  vi.unstubAllGlobals();
});

const box = () => screen.getByLabelText(/Ask about/);
async function submit(text = "Where does a put go?") {
  await fireEvent.input(box(), { target: { value: text } });
  await fireEvent.click(screen.getByRole("button", { name: "Ask" }));
}

it("answers in text; a citation opens the code and moves the map", async () => {
  const ws = new Workspace();
  render(Host, { ws });
  await submit();
  expect(await screen.findByText(/passes a put/)).toBeInTheDocument();
  await fireEvent.click(screen.getByRole("button", { name: "src/router.rs:17" }));
  expect(await screen.findByRole("region", { name: "Code at src/router.rs:17" })).toBeInTheDocument();
  expect(ws.selection).toBe("router_router_route");
  expect(canvasHooks.focus?.ids).toEqual(["router_router_route"]);
});

it("prints names as code, and says which part was not read from the code", async () => {
  render(Route);
  await submit();
  expect(await screen.findByText("MemoryStore", { selector: "code" })).toBeInTheDocument();
  // A sentence does not run into the link before it.
  expect(document.querySelector(".sentences")!.textContent).toMatch(/router\.rs:17\s+In this repository/);
  expect(screen.getByText(/swap it for a database later/)).toBeInTheDocument();
  expect(screen.getByText(/Sentences without a link are your agent's own words/)).toBeInTheDocument();
});

it("has one citation of a reply open at a time, over its paragraphs", async () => {
  const two = JSON.parse(answered);
  two.reply.paragraphs = [18, 19].map((line) => ({ sentences: [{ text: `Line ${line}.`, citations: [{ file: "src/router.rs", line }] }] }));
  ask = JSON.stringify(two);
  render(Route);
  await submit();
  await fireEvent.click(await screen.findByRole("button", { name: "src/router.rs:18" }));
  await fireEvent.click(screen.getByRole("button", { name: "src/router.rs:19" }));
  expect(screen.getAllByRole("region", { name: /^Code at/ })).toHaveLength(1);
  expect(screen.getByRole("button", { name: "src/router.rs:18" })).toHaveAttribute("aria-expanded", "false");
});

it("is a conversation: turns stay, and a follow-up is sent with them", async () => {
  render(Route);
  await submit();
  await screen.findByText(/passes a put/);
  expect(box()).toHaveValue("");
  ask = notInGraph;
  await submit("For how long?");
  expect(await screen.findByText(/does not say how long a value is kept/)).toBeInTheDocument();
  const log = within(screen.getByRole("log"));
  expect(log.getByText("Where does a put go?")).toBeInTheDocument();
  expect(log.getByText("For how long?")).toBeInTheDocument();
  expect(sent[1]!.history).toHaveLength(1);
});

it("Enter sends, Shift+Enter does not", async () => {
  render(Route);
  await fireEvent.input(box(), { target: { value: "Where?" } });
  await fireEvent.keyDown(box(), { key: "Enter", shiftKey: true });
  await fireEvent.keyDown(box(), { key: "Enter", isComposing: true });
  // Safari says so with the code alone.
  await fireEvent.keyDown(box(), { key: "Enter", keyCode: 229 });
  expect(sent).toHaveLength(0);
  await fireEvent.keyDown(box(), { key: "Enter" });
  await waitFor(() => expect(sent).toHaveLength(1));
});

it("asks about the selected code until the reader says otherwise", async () => {
  const ws = new Workspace({
    selection: "x_chatagent",
    trail: [{ id: "sym:x", level: "symbol", label: "ChatAgent", node: "x_chatagent" }],
  });
  render(Host, { ws });
  expect(screen.getByText("ChatAgent")).toBeInTheDocument();
  await submit("What will it mean to implement this?");
  await waitFor(() => expect(sent[0]).toMatchObject({ about: ["x_chatagent"], question: "What will it mean to implement this?" }));
  await screen.findByText(/passes a put/);
  await fireEvent.click(screen.getByRole("button", { name: "Do not ask about ChatAgent" }));
  await submit("And in general?");
  await waitFor(() => expect(sent[1]).toMatchObject({ about: [] }));
});

it("asks about code again when the reader comes back to it", async () => {
  const to = (id: string) => ({ selection: id, trail: [{ id: `sym:${id}`, level: "symbol" as const, label: id, node: id }] });
  const ws = new Workspace(to("one"));
  render(Host, { ws });
  await fireEvent.click(screen.getByRole("button", { name: "Do not ask about one" }));
  expect(screen.queryByRole("button", { name: /Do not ask about/ })).not.toBeInTheDocument();
  ws.select("two");
  await screen.findByRole("button", { name: /Do not ask about/ });
  ws.select("one");
  await submit("What does this do?");
  await waitFor(() => expect(sent[0]).toMatchObject({ about: ["one"] }));
});

it("brings the last turn into view, not the end of the page", async () => {
  const seen: string[] = [];
  const spy = vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
    seen.push(this.textContent ?? "");
  });
  render(Route);
  await submit("First?");
  await screen.findByText(/passes a put/);
  await submit("Second?");
  await waitFor(() => expect(screen.getAllByText(/passes a put/)).toHaveLength(2));
  await waitFor(() => expect(seen.at(-1)).toMatch(/^\s*Second\?.*passes a put/s));
  expect(seen.some((t) => t.includes("Ask about this repository"))).toBe(false);
  spy.mockRestore();
});

it("a second click on Ask does not stop the question", async () => {
  vi.stubGlobal("fetch", vi.fn((_: URL, init?: RequestInit) => new Promise((_ok, no) => init?.signal?.addEventListener("abort", () => no(new DOMException("stopped", "AbortError"))))));
  render(Route);
  const button = screen.getByRole("button", { name: "Ask" });
  await submit();
  // The same button is still there, with Stop beside it.
  expect(button).toBeInTheDocument();
  expect(button).toBeDisabled();
  await fireEvent.click(screen.getByRole("button", { name: "Stop" }));
  expect(await screen.findByText("You stopped this one.")).toBeInTheDocument();
});

it("a question that could not be sent is back in the box", async () => {
  vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify({ code: "invalid_request", message: "too long" }), { status: 400 })));
  render(Route);
  await submit("A long one");
  expect(await screen.findByText(/too long/)).toBeInTheDocument();
  await waitFor(() => expect(box()).toHaveValue("A long one"));
});

it("without an agent Cairn replies from the graph and lists the matching code", async () => {
  ask = noAgent;
  render(Route);
  await submit();
  expect(await screen.findByText(/No local agent is ready/)).toBeInTheDocument();
  expect(screen.getByText(/The closest match is/)).toBeInTheDocument();
  expect(screen.getByRole("link", { name: ".route()" })).toBeVisible();
  expect(screen.queryByText(/your agent's own words/)).not.toBeInTheDocument();
});

it("the conversation is still there when the view opens again, until it is started anew", async () => {
  const first = render(Route);
  await submit();
  await screen.findByText(/passes a put/);
  first.unmount();
  render(Route);
  expect(screen.getByText(/passes a put/)).toBeInTheDocument();
  await fireEvent.click(screen.getByRole("button", { name: "New conversation" }));
  expect(screen.queryByText(/passes a put/)).not.toBeInTheDocument();
});

it("opens settings inline from the gear", async () => {
  render(Route);
  await fireEvent.click(screen.getByRole("button", { name: "Settings" }));
  expect(await screen.findByText("codex login")).toBeInTheDocument();
});
