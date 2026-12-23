/** Live state fed by `api/events`: a version that changes when the graph does, and a short notice. */
export type LiveStatus = "idle" | "updating" | "updated" | "failed";

export const live = $state<{ version: number; status: LiveStatus; message: string }>({
  version: 0,
  status: "idle",
  message: "",
});

/** How long the "updated" notice stays. */
const NOTICE_MS = 4000;
/** How long the app waits for the event stream before it loads without it. */
const OPEN_WAIT_MS = 1000;

/** The part of `EventSource` this module uses, so tests can pass a mock. */
export interface Source {
  addEventListener(type: string, listener: Listener): void;
  close(): void;
}

type Listener = (e: MessageEvent<string>) => void;

function parse(e: MessageEvent<string>): Record<string, unknown> {
  try {
    const v: unknown = JSON.parse(e.data);
    return typeof v === "object" && v !== null ? (v as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}

/**
 * Subscribes to the event stream, then calls `load` once, which loads the app. A
 * `graph_updated` event bumps `live.version`, which the app shell uses to load the open
 * view again. Returns a function that stops it.
 * The URL is relative: the page lives at `/{token}/`, so the token is carried along.
 */
export function connect(load: () => void, open: (url: string) => Source = (u) => new EventSource(u)): () => void {
  const src = open("api/events");
  let timer: ReturnType<typeof setTimeout> | undefined;
  // Events sent while no stream is subscribed are never delivered, so the app is not loaded
  // until the stream is open: every later update is then announced. Any other `open` finds
  // views that may be older than the subscription (a reconnect after the server ended a
  // lagging stream, or a first stream that failed or was too slow), so they load again.
  let waiting = true;
  const start = () => {
    waiting = false;
    clearTimeout(wait);
    load();
  };
  const wait = setTimeout(start, OPEN_WAIT_MS);
  src.addEventListener("open", () => {
    if (waiting) return start();
    clearTimeout(timer);
    live.status = "idle";
    live.version += 1;
  });
  src.addEventListener("error", () => {
    if (waiting) start();
  });
  src.addEventListener("update_started", () => {
    clearTimeout(timer);
    live.status = "updating";
    live.message = "";
  });
  src.addEventListener("graph_updated", (e) => {
    const changed = parse(e)["changed"];
    const n = Array.isArray(changed) ? changed.length : 0;
    // Nothing changed in the graph: no reason to reload the open view.
    if (n > 0) live.version += 1;
    live.status = "updated";
    live.message = `Graph updated, ${n} ${n === 1 ? "node" : "nodes"} changed.`;
    clearTimeout(timer);
    timer = setTimeout(() => {
      if (live.status === "updated") live.status = "idle";
    }, NOTICE_MS);
  });
  src.addEventListener("update_failed", (e) => {
    clearTimeout(timer);
    const message = parse(e)["message"];
    live.status = "failed";
    live.message = typeof message === "string" ? message : "The update failed.";
  });
  return () => {
    clearTimeout(wait);
    clearTimeout(timer);
    src.close();
  };
}
