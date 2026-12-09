// Where the layout runs: inline for small levels (a worker round trip costs
// more than the layout), in a worker above `WORKER_THRESHOLD` cards.
import { cardCount, layoutLevel, type LayoutInput, type LayoutResult } from "./layout";

/** Above this many cards the layout runs in a worker. */
export const WORKER_THRESHOLD = 200;

type Reply = { id: number; result?: LayoutResult; error?: string };

let worker: Worker | null = null;
let seq = 0;
const waiting = new Map<number, { ok: (r: LayoutResult) => void; fail: (e: Error) => void }>();

function getWorker(): Worker | null {
  if (worker) return worker;
  if (typeof Worker === "undefined") return null;
  try {
    worker = new Worker(new URL("./layout.worker.ts", import.meta.url), { type: "module" });
  } catch {
    return null;
  }
  worker.onmessage = (e: MessageEvent<Reply>) => {
    const w = waiting.get(e.data.id);
    if (!w) return;
    waiting.delete(e.data.id);
    if (e.data.result) w.ok(e.data.result);
    else w.fail(new Error(e.data.error ?? "layout failed"));
  };
  worker.onerror = (e) => {
    // A worker that cannot start (blocked, failed to load) fails every pending layout; they rerun inline.
    e.preventDefault();
    for (const w of waiting.values()) w.fail(new Error("layout worker failed"));
    waiting.clear();
    worker?.terminate();
    worker = null;
  };
  return worker;
}

/** Where the last layout ran, for tests and the performance check. */
export const lastRun = { where: "inline" as "inline" | "worker" };

/** Lay out a level, in a worker when it is large. The result is the same either way. */
export async function runLayout(input: LayoutInput): Promise<LayoutResult> {
  const w = cardCount(input) > WORKER_THRESHOLD ? getWorker() : null;
  if (!w) {
    lastRun.where = "inline";
    return layoutLevel(input);
  }
  const id = ++seq;
  try {
    const result = await new Promise<LayoutResult>((ok, fail) => {
      waiting.set(id, { ok, fail });
      w.postMessage({ id, input });
    });
    lastRun.where = "worker";
    return result;
  } catch {
    lastRun.where = "inline";
    return layoutLevel(input);
  }
}
