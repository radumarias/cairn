import { fireEvent, render, screen, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import search from "../../../../fixtures/api/searchNodes.json";
import trace from "../../../../fixtures/api/getTrace.json";
import repoSystem from "../../../../fixtures/api/getRepo.system.json";
import Route from "./Route.svelte";

// The first two hops lie in `cli`, the rest in `core`: only the hop between them crosses.
const crossing = {
  ...trace,
  nodes: trace.nodes.map((n, i) => ({ ...n, file: `${i < 2 ? "cli" : "core"}/${n.file}` })),
};

beforeEach(() => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: URL) => {
      const u = String(url);
      const body = u.includes("/api/search") ? search : u.includes("/api/repo") ? repoSystem : crossing;
      return new Response(JSON.stringify(body), { status: 200, headers: { "content-type": "application/json" } });
    }),
  );
});
afterEach(() => vi.unstubAllGlobals());

async function pick(label: string, name: string) {
  const box = screen.getByLabelText(label);
  await fireEvent.input(box, { target: { value: "store" } });
  await fireEvent.submit(box.closest("form")!);
  const list = await screen.findByRole("list", { name: `${label} candidates` });
  await fireEvent.click(within(list).getByRole("button", { name: new RegExp(`^${name}`) }));
}

it("marks only the hop whose ends lie in different repositories", async () => {
  render(Route);
  await pick("From", "Store");
  await pick("To", "MemoryStore");
  const chain = await screen.findByRole("list", { name: "Trace" });
  await vi.waitFor(() => expect(chain.querySelectorAll("[data-crossing]")).toHaveLength(1));
  expect(within(chain).getAllByText("Crosses repositories")).toHaveLength(1);
});
