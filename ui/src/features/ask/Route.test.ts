import { fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import answered from "../../../../fixtures/api/askQuestion.json?raw";
import noAgent from "../../../../fixtures/api/askQuestion.no-agent.json?raw";
import source from "../../../../fixtures/api/getSource.json?raw";
import agents from "../../../../fixtures/api/listAgents.json?raw";
import { Workspace } from "../../lib/workspace";
import { canvasHooks } from "../canvas/hooks.svelte";
import Route from "./Route.svelte";
import Host from "./testHost.svelte";

function serve(ask: string) {
  vi.stubGlobal("fetch", vi.fn(async (u: URL) => {
    const name = u.pathname.split("/").pop();
    return new Response(name === "ask" ? ask : name === "source" ? source : agents);
  }));
}
afterEach(() => vi.unstubAllGlobals());

async function submit() {
  await fireEvent.input(screen.getByLabelText(/Ask about/), { target: { value: "Where does a put go?" } });
  await fireEvent.click(screen.getByRole("button", { name: "Ask" }));
}

it("shows the answer; a citation opens the code and moves the map", async () => {
  serve(answered);
  const ws = new Workspace();
  render(Host, { ws });
  await submit();
  expect(await screen.findByText(/passes a put/)).toBeInTheDocument();
  await fireEvent.click(screen.getByRole("button", { name: "src/router.rs:17" }));
  expect(await screen.findByRole("region", { name: "Code at src/router.rs:17" })).toBeInTheDocument();
  expect(ws.selection).toBe("router_router_route");
  expect(canvasHooks.focus?.ids).toEqual(["router_router_route"]);
});

it("without an agent still lists the matching code and explains", async () => {
  serve(noAgent);
  render(Route);
  await submit();
  expect(await screen.findByText(/No local agent is ready/)).toBeInTheDocument();
  expect(screen.getByRole("link", { name: ".route()" })).toBeInTheDocument();
});

it("opens settings inline from the gear", async () => {
  serve(noAgent);
  render(Route);
  await fireEvent.click(screen.getByRole("button", { name: "Settings" }));
  expect(await screen.findByText("codex login")).toBeInTheDocument();
});
