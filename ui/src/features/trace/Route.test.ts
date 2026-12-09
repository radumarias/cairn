import { fireEvent, render, screen, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import search from "../../../../fixtures/api/searchNodes.json?raw";
import trace from "../../../../fixtures/api/getTrace.json?raw";
import none from "../../../../fixtures/api/getTrace.none.json?raw";
import Route from "./Route.svelte";

let traceBody = trace;
beforeEach(() => {
  traceBody = trace;
  vi.stubGlobal(
    "fetch",
    vi.fn(
      async (url: URL) =>
        new Response(String(url).includes("/api/search") ? search : traceBody, {
          status: 200,
        }),
    ),
  );
});
afterEach(() => vi.unstubAllGlobals());

async function pick(label: string, name: string) {
  const box = screen.getByLabelText(label);
  await fireEvent.input(box, { target: { value: "store" } });
  await fireEvent.submit(box.closest("form")!);
  const list = await screen.findByRole("list", { name: `${label} candidates` });
  await fireEvent.click(
    within(list).getByRole("button", { name: new RegExp(`^${name}`) }),
  );
}

it("draws the hops in API order, each linked to its code with file:line", async () => {
  render(Route);
  await pick("From", "Store");
  await pick("To", "MemoryStore");
  const chain = await screen.findByRole("list", { name: "Trace" });
  const links = within(chain).getAllByRole("link");
  expect(links.map((a) => a.textContent)).toEqual([
    "main()",
    "run()",
    "handle()",
    ".route()",
    ".get()",
  ]);
  expect(links[0]).toHaveAttribute("href", "#/node?id=main_main");
  expect(chain).toHaveTextContent("src/main.rs:3");
  expect(chain).toHaveTextContent("calls · EXTRACTED");
  expect(chain).toHaveTextContent("at src/router.rs:15");
  const hops = within(chain).getAllByText("Weakest hop");
  expect(hops).toHaveLength(1);
  expect(chain.querySelectorAll(".edge")[3]).toContainElement(hops[0]!);
  expect(
    String((vi.mocked(fetch).mock.calls.at(-1) as unknown[])[0]),
  ).toContain("directed=true");
});

it("refetches undirected and says so when no path exists", async () => {
  render(Route);
  await pick("From", "Store");
  await pick("To", "MemoryStore");
  await screen.findByRole("list", { name: "Trace" });
  traceBody = none;
  await fireEvent.click(screen.getByRole("checkbox"));
  expect(await screen.findByRole("status")).toHaveTextContent(
    "No path connects",
  );
  expect(
    String((vi.mocked(fetch).mock.calls.at(-1) as unknown[])[0]),
  ).toContain("directed=false");
});

it("renders repository text as plain text", async () => {
  traceBody = trace.replace('"main()"', '"<img src=x onerror=alert(1)>"');
  render(Route);
  await pick("From", "Store");
  await pick("To", "MemoryStore");
  await screen.findByRole("list", { name: "Trace" });
  expect(document.querySelector("img")).toBeNull();
});

it("shows the direction of a reversed hop and the directed hint", async () => {
  const t = JSON.parse(trace);
  [t.edges[0].source, t.edges[0].target] = [
    t.edges[0].target,
    t.edges[0].source,
  ];
  traceBody = JSON.stringify(t);
  render(Route);
  await pick("From", "Store");
  await pick("To", "MemoryStore");
  const chain = await screen.findByRole("list", { name: "Trace" });
  expect(chain.querySelector(".edge")).toHaveTextContent("← calls");
  traceBody = none;
  await fireEvent.click(screen.getByRole("checkbox"));
  await fireEvent.click(screen.getByRole("checkbox"));
  expect(await screen.findByRole("status")).toHaveTextContent(
    "Try the undirected view",
  );
});
