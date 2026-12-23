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

function start(load: () => void = vi.fn()) {
  const mock = new Mock();
  const stop = connect(load, (u) => {
    mock.url = u;
    return mock;
  });
  return { mock, stop, load };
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

it("loads the app once the stream is subscribed, so an update before that is not missed", () => {
  let served = "S1";
  let shown = "";
  const load = vi.fn(() => void (shown = served));
  const { mock } = start(load);
  // A refresh finishes before the stream subscribes: this tab gets no graph_updated for it.
  served = "S2";
  mock.emit("open", {});
  expect(shown).toBe("S2");
  expect(load).toHaveBeenCalledOnce();
  expect(live.version).toBe(0);
});

it.each(["slow", "failing"])("loads without a %s stream, and loads again when it opens", (stream) => {
  vi.useFakeTimers();
  const { mock, load } = start();
  if (stream === "failing") mock.emit("error", {});
  else vi.advanceTimersByTime(1000);
  expect(load).toHaveBeenCalledOnce();
  mock.emit("open", {});
  expect(live.version).toBe(1);
  vi.advanceTimersByTime(1000);
  expect(load).toHaveBeenCalledOnce();
});

it("loads again when the stream reopens", () => {
  const { mock, load } = start();
  mock.emit("open", {});
  mock.emit("update_started", { files: [] });
  mock.emit("error", {});
  mock.emit("open", {});
  expect(load).toHaveBeenCalledOnce();
  expect(live.version).toBe(1);
  expect(live.status).toBe("idle");
});
