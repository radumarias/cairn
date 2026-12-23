import { render, screen } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import LiveNotice from "./LiveNotice.svelte";
import { connect, live, type Source } from "./live.svelte";

class Mock implements Source {
  handlers = new Map<string, (e: MessageEvent<string>) => void>();
  closed = false;
  url = "";
  addEventListener(type: string, l: (e: MessageEvent<string>) => void) {
    this.handlers.set(type, l);
  }
  close() {
    this.closed = true;
  }
  emit(type: string, data: unknown) {
    this.handlers.get(type)?.(new MessageEvent(type, { data: JSON.stringify(data) }));
  }
}

function start() {
  const mock = new Mock();
  const stop = connect((u) => {
    mock.url = u;
    return mock;
  });
  return { mock, stop };
}

afterEach(() => {
  vi.useRealTimers();
  live.version = 0;
  live.status = "idle";
  live.message = "";
});

it("uses a relative url and bumps the version on graph_updated", () => {
  const { mock, stop } = start();
  expect(mock.url).toBe("api/events");
  mock.emit("update_started", { type: "update_started", files: ["a.rs"] });
  expect(live.status).toBe("updating");
  mock.emit("graph_updated", { type: "graph_updated", changed: ["a", "b"] });
  expect(live.version).toBe(1);
  expect(live.status).toBe("updated");
  expect(live.message).toContain("2 nodes");
  mock.emit("graph_updated", { changed: [] });
  expect(live.version).toBe(1);
  stop();
  expect(mock.closed).toBe(true);
});

it("the updated notice fades", () => {
  vi.useFakeTimers();
  const { mock } = start();
  mock.emit("graph_updated", { changed: [] });
  vi.advanceTimersByTime(5000);
  expect(live.status).toBe("idle");
});

it("shows the error on update_failed and keeps the version", async () => {
  const { mock } = start();
  mock.emit("update_failed", { type: "update_failed", message: "boom" });
  expect(live.version).toBe(0);
  render(LiveNotice);
  expect(await screen.findByRole("alert")).toHaveTextContent("boom");
});

it("loads again on the first open: an update finished before the stream subscribed", () => {
  let served = "S1";
  const { mock } = start();
  // The view's first request is answered, then a refresh swaps the graph. Nothing is
  // subscribed yet, so no graph_updated reaches this tab.
  let shown = served;
  const loadedAt = live.version;
  served = "S2";
  mock.emit("open", {});
  if (live.version !== loadedAt) shown = served;
  expect(shown).toBe("S2");
});

it("loads again when the stream reopens", () => {
  const { mock } = start();
  mock.emit("open", {});
  mock.emit("update_started", { files: [] });
  mock.emit("open", {});
  expect(live.version).toBe(2);
  expect(live.status).toBe("idle");
});
