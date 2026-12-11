import { fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import agents from "../../../../fixtures/api/listAgents.json?raw";
import selected from "../../../../fixtures/api/selectAgent.json?raw";
import { readerLevel } from "../../lib/narration";
import Settings from "./Settings.svelte";

afterEach(() => {
  vi.unstubAllGlobals();
  readerLevel.set("intermediate");
});

it("lists agents, shows the sign-in command, has no key field, and saves the choice", async () => {
  vi.stubGlobal("fetch", vi.fn(async (_u: URL, init?: RequestInit) => new Response(init?.method === "POST" ? selected : agents)));
  const { container } = render(Settings);
  expect(await screen.findByText("codex login")).toBeInTheDocument();
  expect(screen.getAllByText("not installed")).toHaveLength(2);
  expect(container.querySelector('input[type="password"], input[type="text"]')).toBeNull();
  expect(screen.getByRole("radio", { name: /codex/ })).toBeDisabled();
  await fireEvent.click(screen.getByRole("button", { name: /first ready/ }));
  const [u, init] = vi.mocked(fetch).mock.calls.find(([, i]) => (i as RequestInit | undefined)?.method === "POST")!;
  expect((u as URL).pathname).toMatch(/agents\/select$/);
  expect(JSON.parse((init as RequestInit).body as string)).toEqual({ id: null });
});

it("changes the reader level", async () => {
  vi.stubGlobal("fetch", vi.fn(async () => new Response(agents)));
  render(Settings);
  await fireEvent.click(screen.getByRole("radio", { name: "expert" }));
  expect(readerLevel.value).toBe("expert");
});

it("works with no agent found", async () => {
  vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify({ agents: [], selected: null }))));
  render(Settings);
  expect(await screen.findByText(/No agent is ready/)).toBeInTheDocument();
});

it("keeps the radios on the saved choice when saving fails", async () => {
  vi.stubGlobal("fetch", vi.fn(async (_u: URL, init?: RequestInit) =>
    init?.method === "POST" ? new Response(JSON.stringify({ code: "internal", message: "no" }), { status: 500 }) : new Response(agents)));
  render(Settings);
  await screen.findByText("codex login");
  await fireEvent.click(screen.getByRole("button", { name: /first ready/ }));
  expect(await screen.findByRole("alert")).toBeInTheDocument();
  expect(screen.getByRole("radio", { name: /claude-code/ })).toBeChecked();
});
