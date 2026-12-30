import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import agents from "../../../../../fixtures/api/listAgents.json?raw";
import search from "../../../../../fixtures/api/searchNodes.json?raw";
import Palette from "../Palette.svelte";
import { availability } from "./agent";

const nodes = JSON.parse(search).nodes;
const urls = () => vi.mocked(fetch).mock.calls.map((c) => new URL(String(c[0])).pathname);

function route(over: Partial<Record<string, () => Response>> = {}) {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (u: URL | string) => {
      const path = new URL(String(u)).pathname;
      const hit = Object.entries(over).find(([k]) => path.endsWith(k));
      if (hit) return hit[1]!();
      if (path.endsWith("/api/agents")) return new Response(agents);
      return new Response(search);
    }),
  );
}

beforeEach(() => {
  location.hash = "";
});
afterEach(() => vi.unstubAllGlobals());

const said = (text: string) => ({ author: "agent", paragraphs: [{ sentences: [{ text, citations: [] }] }] });

async function openSemantic(text: string) {
  render(Palette);
  await fireEvent.keyDown(window, { key: "k", ctrlKey: true });
  const box = await screen.findByLabelText("Search by name or path");
  await fireEvent.input(box, { target: { value: text } });
  return box;
}

it("explains why semantic is off when no agent is ready", async () => {
  route({ "/api/agents": () => new Response(JSON.stringify({ agents: [], selected: null })) });
  await openSemantic("x");
  const why = await screen.findByTestId("semantic-why");
  expect(why).toHaveTextContent(/No local agent found/);
  await fireEvent.click(screen.getByRole("button", { name: "Semantic" }));
  expect(screen.getByRole("button", { name: "Semantic" })).toHaveAttribute("aria-pressed", "false");
  expect(urls().some((p) => p.endsWith("/api/search/semantic"))).toBe(false);
});

it("names the sign-in command for an installed, signed-out agent", () => {
  const a = availability({
    agents: [{ id: "codex", installed: true, signed_in: false, version: "1", sign_in_command: "codex login" }],
    selected: null,
  });
  expect(a).toEqual({ ready: false, reason: "codex is installed but not signed in. Run `codex login`." });
});

it("falls back to fuzzy search with a reason when the agent route is missing", async () => {
  route({ "/api/search/semantic": () => new Response("{}", { status: 404 }) });
  const box = await openSemantic("payment retry");
  await waitFor(() => expect(screen.getByRole("button", { name: "Semantic" })).not.toHaveAttribute("aria-disabled", "true"));
  await fireEvent.click(screen.getByRole("button", { name: "Semantic" }));
  await fireEvent.keyDown(box, { key: "Enter" });
  expect(await screen.findByText(/no semantic search yet. Showing fuzzy results/)).toBeInTheDocument();
  expect(urls().at(-1)).toMatch(/\/api\/search$/);
  expect(await within(screen.getByRole("listbox")).findAllByRole("option")).toHaveLength(nodes.length);
});

it("shows the agent's order and says it was ranked", async () => {
  const reversed = [...nodes].reverse();
  route({ "/api/search/semantic": () => new Response(JSON.stringify({ reply: said("Start with `save`."), nodes: reversed, ranked: 2 })) });
  const box = await openSemantic("where are notes stored");
  await waitFor(() => expect(screen.getByRole("button", { name: "Semantic" })).not.toHaveAttribute("aria-disabled", "true"));
  await fireEvent.click(screen.getByRole("button", { name: "Semantic" }));
  await fireEvent.keyDown(box, { key: "Enter" });
  await waitFor(() => expect(screen.getByText(/Ranked by meaning: the top 2/)).toBeInTheDocument());
  expect(screen.getByText(/Start with/)).toHaveTextContent("Start with save.");
  expect(screen.getByText(/your agent's own words/)).toBeInTheDocument();
  const first = (await within(screen.getByRole("listbox")).findAllByRole("option"))[0];
  expect(first).toHaveTextContent(reversed[0].label);
  await fireEvent.keyDown(box, { key: "Enter" });
  await waitFor(() => expect(location.hash).toBe(`#/node?id=${encodeURIComponent(reversed[0].id)}`));
});

it("an answer to an old question does not appear under a new one", async () => {
  let answer: (r: Response) => void = () => {};
  route({ "/api/search/semantic": () => new Promise<Response>((ok) => (answer = ok)) as unknown as Response });
  const box = await openSemantic("where are notes saved");
  await waitFor(() => expect(screen.getByRole("button", { name: "Semantic" })).not.toHaveAttribute("aria-disabled", "true"));
  await fireEvent.click(screen.getByRole("button", { name: "Semantic" }));
  await fireEvent.keyDown(box, { key: "Enter" });
  expect(await screen.findByText(/to rank the candidates/)).toBeInTheDocument();
  await fireEvent.input(box, { target: { value: "how is auth checked" } });
  expect(screen.queryByText(/to rank the candidates/)).not.toBeInTheDocument();
  answer(new Response(JSON.stringify({ reply: said("Start with save."), nodes, ranked: 1 })));
  await new Promise((ok) => setTimeout(ok, 20));
  expect(screen.queryByText("Start with save.")).not.toBeInTheDocument();
  // Enter asks the new question at once.
  const before = urls().filter((p) => p.endsWith("/semantic")).length;
  await fireEvent.keyDown(box, { key: "Enter" });
  await waitFor(() => expect(urls().filter((p) => p.endsWith("/semantic"))).toHaveLength(before + 1));
});

it("shows what the agent says when none of the candidates fits", async () => {
  route({ "/api/search/semantic": () => new Response(JSON.stringify({ reply: said("None of these does that."), nodes, ranked: 0 })) });
  const box = await openSemantic("where is the billing");
  await waitFor(() => expect(screen.getByRole("button", { name: "Semantic" })).not.toHaveAttribute("aria-disabled", "true"));
  await fireEvent.click(screen.getByRole("button", { name: "Semantic" }));
  await fireEvent.keyDown(box, { key: "Enter" });
  expect(await screen.findByText("None of these does that.")).toBeInTheDocument();
  expect(screen.queryByText(/Ranked by meaning/)).not.toBeInTheDocument();
  // The words belong to what was asked: they go when the question changes.
  await fireEvent.input(box, { target: { value: "something else" } });
  expect(screen.queryByText("None of these does that.")).not.toBeInTheDocument();
});
