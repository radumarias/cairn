import { render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import repo from "../../../../fixtures/api/getRepo.json?raw";
import Route from "./Route.svelte";

beforeEach(() => vi.stubGlobal("fetch", vi.fn(async () => new Response(repo, { status: 200 }))));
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
