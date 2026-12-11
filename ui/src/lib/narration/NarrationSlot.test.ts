import { render, screen, fireEvent } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import got from "../../../../fixtures/api/getNarration.json?raw";
import empty from "../../../../fixtures/api/getNarration.empty.json?raw";
import generated from "../../../../fixtures/api/generateNarration.json?raw";
import source from "../../../../fixtures/api/getSource.json?raw";
import NarrationSlot from "./NarrationSlot.svelte";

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
  serve(empty, generated);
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
