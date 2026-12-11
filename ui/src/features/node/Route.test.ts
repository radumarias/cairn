import { render, screen, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import external from "../../../../fixtures/api/getNode.external.json?raw";
import node from "../../../../fixtures/api/getNode.json?raw";
import neighbours from "../../../../fixtures/api/getNeighbours.json?raw";
import source from "../../../../fixtures/api/getSource.json?raw";
import notFound from "../../../../fixtures/api/error.not_found.json?raw";
import narrated from "../../../../fixtures/api/getNarration.json?raw";
import notNarrated from "../../../../fixtures/api/getNarration.empty.json?raw";
import Route from "./Route.svelte";

function serve(table: Record<string, [number, string]>) {
  vi.stubGlobal("fetch", vi.fn(async (u: URL) => {
    const [status, body] = table[u.pathname.split("/").pop()!] ?? [500, "{}"];
    return new Response(body, { status });
  }));
}
beforeEach(() => { location.hash = "#/node?id=router_router_route"; });
afterEach(() => vi.unstubAllGlobals());

it("shows the node, its highlighted code and grouped relationships", async () => {
  serve({ node: [200, node], neighbours: [200, neighbours], source: [200, source] });
  const { container } = render(Route);
  expect(await screen.findByRole("heading", { name: /\.route\(\)/ })).toBeInTheDocument();
  expect(screen.getByText("Picks the store call that answers a request.")).toBeInTheDocument();
  expect(screen.getByText(/lines 13 to 21/)).toBeInTheDocument();
  expect(await vi.waitFor(() => { const h = container.querySelectorAll(".cm-hl-line"); expect(h.length).toBe(9); return h; })).toBeTruthy();
  // inferred edges carry their score and differ from extracted ones
  const inferred = screen.getAllByText("INFERRED 0.80");
  expect(inferred).toHaveLength(2);
  const src = vi.mocked(fetch).mock.calls.map((c) => c[0] as URL).find((u) => u.pathname.endsWith("/source"))!;
  expect(src.searchParams.get("start")).toBe("10");
  expect(src.searchParams.get("end")).toBe("24");
  expect(inferred[0]).toHaveClass("inferred");
  const calls = screen.getByRole("heading", { name: "calls" }).nextElementSibling as HTMLElement;
  expect(within(calls).getByText("EXTRACTED")).not.toHaveClass("inferred");
  expect(screen.getByRole("link", { name: "handle()" })).toHaveAttribute("href", "#/node?id=server_handle");
});

it("explains a node without source", async () => {
  serve({ node: [200, external], neighbours: [200, JSON.stringify({ nodes: [], edges: [] })] });
  render(Route);
  expect(await screen.findByText(/No source in this repository/)).toBeInTheDocument();
  expect(screen.getByText(/no relationships/)).toBeInTheDocument();
});

it("shows an error for an unknown node", async () => {
  serve({ node: [404, notFound], neighbours: [404, notFound] });
  render(Route);
  expect(await screen.findByRole("alert")).toHaveTextContent("not in the graph");
});

it("shows an empty state without an id", () => {
  location.hash = "#/node";
  serve({});
  render(Route);
  expect(screen.getByText(/No node selected/)).toBeInTheDocument();
});

it("shows a cached explanation with its citations, and never asks the agent by itself", async () => {
  serve({ node: [200, node], neighbours: [200, neighbours], source: [200, source], narration: [200, narrated] });
  render(Route);
  expect(await screen.findByText(/answers a read by asking the store/)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "src/router.rs:15" })).toBeInTheDocument();
  // The doc comment stays beside it.
  expect(screen.getByText("Picks the store call that answers a request.")).toBeInTheDocument();
  expect(vi.mocked(fetch).mock.calls.some(([, i]) => (i as RequestInit | undefined)?.method === "POST")).toBe(false);
});

it("offers Explain when nothing is cached", async () => {
  serve({ node: [200, node], neighbours: [200, neighbours], source: [200, source], narration: [200, notNarrated.replace('"agent_ready": false', '"agent_ready": true')] });
  render(Route);
  expect(await screen.findByRole("button", { name: "Explain with the agent" })).toBeInTheDocument();
  expect(screen.queryByText(/No agent explanation yet/)).toBeNull();
});
