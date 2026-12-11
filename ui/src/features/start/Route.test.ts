import { render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import repo from "../../../../fixtures/api/getRepo.json?raw";
import Route from "./Route.svelte";

function serve(body: string) {
  vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
}

beforeEach(() => serve(repo));
afterEach(() => vi.unstubAllGlobals());

it("renders from one API call", async () => {
  render(Route);
  expect(await screen.findByRole("heading", { name: "pebble" })).toBeInTheDocument();
  expect(screen.getByText(/tiny key-value service/)).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "server and router" })).toBeInTheDocument();
  expect(screen.getByRole("link", { name: "main()" })).toHaveAttribute("href", "#/node?id=main_main");
  expect(screen.getByRole("link", { name: ".route()" })).toBeInTheDocument();
  expect(screen.getByText("Follow a request")).toBeInTheDocument();
  expect(fetch).toHaveBeenCalledOnce();
});

it("shows only the README's first paragraph, as text, before the areas (#73)", async () => {
  const r = JSON.parse(repo);
  r.readme = [
    "# pebble",
    "",
    "[![CI](https://x/b.svg)](https://x)",
    "",
    "pebble is a **tiny** service <img src=x onerror=alert(1)>.",
    "",
    "## Install",
    "",
    "Run `cargo install pebble` and much more text the first screen has no room for.",
  ].join("\n");
  serve(JSON.stringify(r));
  const { container } = render(Route);
  const intro = await screen.findByText("pebble is a tiny service .");
  expect(container.querySelector("img")).toBeNull();
  expect(screen.queryByText(/cargo install/)).toBeNull();
  expect(screen.queryByText(/# pebble/)).toBeNull();
  const areas = screen.getByRole("heading", { name: "Areas" });
  expect(intro.compareDocumentPosition(areas) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
});
