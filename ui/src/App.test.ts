import { render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import repo from "../../fixtures/api/getRepo.json?raw";
import App from "./App.svelte";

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
  render(App);
  expect(screen.queryByRole("heading", { name: "Map" })).not.toBeInTheDocument();
  location.hash = "#/map";
  window.dispatchEvent(new HashChangeEvent("hashchange"));
  expect(await screen.findByRole("heading", { name: "Map" })).toBeInTheDocument();
});
