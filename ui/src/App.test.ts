import { render, screen } from "@testing-library/svelte";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import App from "./App.svelte";

const repo = readFileSync(resolve(__dirname, "../../fixtures/api/getRepo.json"), "utf8");

beforeEach(() => {
  vi.stubGlobal("fetch", vi.fn(async () => new Response(repo, { status: 200 })));
  location.hash = "";
});
afterEach(() => vi.unstubAllGlobals());

it("shows the navigation and the repository summary", async () => {
  render(App);
  for (const label of ["Start here", "Map", "Paths", "Trace", "Ask", "Change prep", "Progress"]) {
    expect(screen.getByRole("link", { name: label })).toBeInTheDocument();
  }
  expect(await screen.findByRole("heading", { name: "pebble" })).toBeInTheDocument();
  expect(fetch).toHaveBeenCalledOnce();
  const url = String((vi.mocked(fetch).mock.calls[0] as unknown[])[0]);
  expect(url).toMatch(/\/api\/repo$/);
});

it("switches view on the URL fragment", async () => {
  location.hash = "#/map";
  render(App);
  expect(screen.getByRole("heading", { name: "Map" })).toBeInTheDocument();
});
