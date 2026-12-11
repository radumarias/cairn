import { render, screen, fireEvent } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import got from "../../../../fixtures/api/getNarration.json?raw";
import empty from "../../../../fixtures/api/getNarration.empty.json?raw";
import generated from "../../../../fixtures/api/generateNarration.json?raw";
import source from "../../../../fixtures/api/getSource.json?raw";
import NarrationSlot from "./NarrationSlot.svelte";

/** A fixture with `agent_ready` set. */
const withReady = (raw: string, ready: boolean) => JSON.stringify({ ...JSON.parse(raw), agent_ready: ready });
/** The empty slot as the server sends it when an agent is ready. */
const emptyReady = withReady(empty, true);

function serve(get: string, post: string) {
  vi.stubGlobal("fetch", vi.fn(async (u: URL, init?: RequestInit) => {
    const name = u.pathname.split("/").pop();
    if (name === "source") return new Response(source);
    return new Response(init?.method === "POST" ? post : get);
  }));
}
afterEach(() => vi.unstubAllGlobals());

it("shows a cached narration and opens the code at a citation", async () => {
  serve(got, generated);
  render(NarrationSlot, { kind: "node", id: "router_router_route" });
  expect(await screen.findByText(/answers a read/)).toBeInTheDocument();
  expect(screen.queryByText("stale")).toBeNull();
  await fireEvent.click(screen.getByRole("button", { name: "src/router.rs:15" }));
  expect(await screen.findByRole("region", { name: "Code at src/router.rs:15" })).toBeInTheDocument();
  const src = vi.mocked(fetch).mock.calls.map((c) => c[0] as URL).find((u) => u.pathname.endsWith("/source"))!;
  expect(src.searchParams.get("file")).toBe("src/router.rs");
  expect(src.searchParams.get("start")).toBe("10");
  expect(src.searchParams.get("end")).toBe("20");
});

it("generates on open when nothing is cached", async () => {
  serve(emptyReady, generated);
  render(NarrationSlot, { kind: "node", id: "router_router_route" });
  expect(await screen.findByText(/answers a read/)).toBeInTheDocument();
  expect(vi.mocked(fetch).mock.calls.some(([, i]) => (i as RequestInit | undefined)?.method === "POST")).toBe(true);
});

it("marks a stale narration", async () => {
  serve(got.replace('"stale": false', '"stale": true'), generated);
  render(NarrationSlot, { kind: "node", id: "router_router_route" });
  expect(await screen.findByText("stale")).toBeInTheDocument();
});

it("shows the fallback when no agent wrote anything", async () => {
  serve(empty, empty);
  render(NarrationSlot, { kind: "node", id: "x", fallback: { signature: "fn route()", doc: "Picks the call." } });
  expect(await screen.findByText("Picks the call.")).toBeInTheDocument();
  expect(screen.getByText("fn route()")).toBeInTheDocument();
});

it("shows the fallback when the request fails", async () => {
  vi.stubGlobal("fetch", vi.fn(async () => new Response("{}", { status: 500 })));
  render(NarrationSlot, { kind: "node", id: "x", fallback: { summary: "A summary." } });
  expect(await screen.findByText("A summary.")).toBeInTheDocument();
});

it("writes a stale narration again on request, with a POST for the same slot", async () => {
  serve(got.replace('"stale": false', '"stale": true'), generated);
  render(NarrationSlot, { kind: "node", id: "router_router_route", level: "expert" });
  expect(await screen.findByText("stale")).toBeInTheDocument();
  // Reading a stale narration does not call the agent by itself.
  expect(vi.mocked(fetch).mock.calls.some(([, i]) => (i as RequestInit | undefined)?.method === "POST")).toBe(false);
  await fireEvent.click(screen.getByRole("button", { name: "Write it again" }));
  await vi.waitFor(() => expect(screen.queryByText("stale")).toBeNull());
  const [, init] = vi.mocked(fetch).mock.calls.find(([, i]) => (i as RequestInit | undefined)?.method === "POST")!;
  expect(JSON.parse(String((init as RequestInit).body))).toEqual({ kind: "node", id: "router_router_route", level: "expert" });
  expect(screen.getByText(/answers a read/)).toBeInTheDocument();
});

it("keeps the old narration and says so when it cannot be written again", async () => {
  const old = got.replace('"stale": false', '"stale": true');
  serve(old, old);
  render(NarrationSlot, { kind: "node", id: "router_router_route" });
  await fireEvent.click(await screen.findByRole("button", { name: "Write it again" }));
  expect(await screen.findByText(/could not write it again/)).toBeInTheDocument();
  expect(screen.getByText("stale")).toBeInTheDocument();
  expect(screen.getByText(/answers a read/)).toBeInTheDocument();
});

it("only reads the cache when told not to generate, and explains on request", async () => {
  serve(emptyReady, generated);
  render(NarrationSlot, { kind: "node", id: "router_router_route", generate: false, fallback: { doc: "Picks the call." } });
  const explain = await screen.findByRole("button", { name: "Explain with the agent" });
  expect(screen.getByText("Picks the call.")).toBeInTheDocument();
  expect(screen.queryByText(/No agent explanation yet/)).toBeNull();
  expect(vi.mocked(fetch).mock.calls.some(([, i]) => (i as RequestInit | undefined)?.method === "POST")).toBe(false);
  await fireEvent.click(explain);
  expect(await screen.findByText(/answers a read/)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Explain with the agent" })).toBeNull();
});

it("says why nothing came of Explain when the answer cited no code", async () => {
  serve(emptyReady, emptyReady);
  render(NarrationSlot, { kind: "node", id: "x", generate: false });
  await fireEvent.click(await screen.findByRole("button", { name: "Explain with the agent" }));
  expect(await screen.findByText(/cited no code/)).toBeInTheDocument();
});

it("shows the code's own words while the agent writes", async () => {
  let answer: (r: Response) => void = () => {};
  vi.stubGlobal("fetch", vi.fn(async (_u: URL, init?: RequestInit) =>
    init?.method === "POST" ? new Promise<Response>((ok) => (answer = ok)) : new Response(emptyReady)));
  render(NarrationSlot, { kind: "node", id: "x", fallback: { doc: "Own words." } });
  expect(await screen.findByText("Own words.")).toBeInTheDocument();
  expect(screen.getByText("Writing the explanation...")).toBeInTheDocument();
  // Still there once the agent has been asked and has not answered yet.
  await vi.waitFor(() => expect(vi.mocked(fetch).mock.calls.some(([, i]) => (i as RequestInit | undefined)?.method === "POST")).toBe(true));
  expect(screen.getByText("Own words.")).toBeInTheDocument();
  answer(new Response(generated));
  expect(await screen.findByText(/answers a read/)).toBeInTheDocument();
  expect(screen.queryByText("Own words.")).toBeNull();
});

it("offers to ask again after a generate-on-open write gave nothing", async () => {
  serve(emptyReady, emptyReady);
  render(NarrationSlot, { kind: "node", id: "x" });
  expect(await screen.findByText(/No agent explanation yet/)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Explain with the agent" })).toBeInTheDocument();
});

it("keeps Explain when a cache-only read fails for a reason other than a missing slot", async () => {
  vi.stubGlobal("fetch", vi.fn(async () => new Response("{}", { status: 500 })));
  render(NarrationSlot, { kind: "node", id: "x", generate: false });
  expect(await screen.findByRole("button", { name: "Explain with the agent" })).toBeInTheDocument();
  expect(screen.queryByText(/No explanation available/)).toBeNull();
});

it("stays quiet when a cache-only slot cannot be read", async () => {
  vi.stubGlobal("fetch", vi.fn(async () => new Response("{}", { status: 404 })));
  render(NarrationSlot, { kind: "node", id: "x", generate: false, fallback: { doc: "Own words." } });
  expect(await screen.findByText("Own words.")).toBeInTheDocument();
  expect(screen.queryByText(/No explanation available/)).toBeNull();
  expect(screen.queryByRole("button", { name: "Explain with the agent" })).toBeNull();
});

it("offers no agent when none is ready: no button, no write on open", async () => {
  serve(empty, generated);
  render(NarrationSlot, { kind: "node", id: "x", fallback: { doc: "Own words." } });
  expect(await screen.findByText("Own words.")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Explain with the agent" })).toBeNull();
  expect(vi.mocked(fetch).mock.calls.some(([, i]) => (i as RequestInit | undefined)?.method === "POST")).toBe(false);
});

it("does not offer to write a stale narration again when no agent is ready", async () => {
  serve(withReady(got.replace('"stale": false', '"stale": true'), false), generated);
  render(NarrationSlot, { kind: "node", id: "router_router_route" });
  expect(await screen.findByText("stale")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Write it again" })).toBeNull();
});

it("says no agent is ready when Explain finds the agent gone", async () => {
  serve(emptyReady, empty);
  render(NarrationSlot, { kind: "node", id: "x", generate: false });
  await fireEvent.click(await screen.findByRole("button", { name: "Explain with the agent" }));
  expect(await screen.findByText(/No agent is ready/)).toBeInTheDocument();
});
