import { afterEach, describe, expect, it, vi } from "vitest";
import { CARD, CHIP, CONTAINER, cardCount, layoutLevel, type LayoutInput, type Placed } from "./layout";
import { WORKER_THRESHOLD, lastRun, runLayout } from "./run-layout";

/** A level like a real one: chains, a fan-out, loose cards, and containers with flows inside. */
function level(n: number, containers = 3): LayoutInput {
  const boxes: LayoutInput["boxes"] = [];
  const edges: LayoutInput["edges"] = [];
  for (let i = 0; i < n; i++) {
    const id = `b${i}`;
    if (i < containers) {
      const kids = Array.from({ length: 5 + i }, (_, k) => ({ id: `${id}/k${k}`, ...CHIP }));
      const inner = kids.slice(1).map((k, j) => ({ source: kids[j]!.id, target: k.id }));
      boxes.push({ id, ...CARD, inner: { boxes: kids, edges: inner } });
    } else boxes.push({ id, ...CARD });
  }
  // A chain over the first half, a fan-out from b1, the rest loose.
  for (let i = 1; i < n / 2; i++) edges.push({ source: `b${i - 1}`, target: `b${i}` });
  for (let i = Math.ceil(n / 2); i < (3 * n) / 4; i++) edges.push({ source: "b1", target: `b${i}` });
  return { boxes, edges, aspect: 1.25 };
}

function overlaps(a: Placed, b: Placed): boolean {
  return a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;
}

describe("layoutLevel", () => {
  it("gives the same positions for the same input", () => {
    const a = layoutLevel(level(40));
    const b = layoutLevel(structuredClone(level(40)));
    expect(JSON.stringify(b)).toBe(JSON.stringify(a));
  });

  it("places every box, with no two top-level boxes or two cards of one container overlapping", () => {
    const input = level(40);
    const { placed } = layoutLevel(input);
    const top = input.boxes.map((b) => placed[b.id]!);
    expect(top.every(Boolean)).toBe(true);
    for (let i = 0; i < top.length; i++) for (let j = i + 1; j < top.length; j++) expect(overlaps(top[i]!, top[j]!)).toBe(false);
    for (const b of input.boxes.filter((b) => b.inner)) {
      const box = placed[b.id]!;
      const kids = b.inner!.boxes.map((k) => placed[k.id]!);
      for (const k of kids) {
        expect(k.parent).toBe(b.id);
        // Inside the container, below its header.
        expect(k.x).toBeGreaterThanOrEqual(CONTAINER.pad);
        expect(k.y).toBeGreaterThanOrEqual(CONTAINER.header);
        expect(k.x + k.width).toBeLessThanOrEqual(box.width);
        expect(k.y + k.height).toBeLessThanOrEqual(box.height);
      }
      for (let i = 0; i < kids.length; i++) for (let j = i + 1; j < kids.length; j++) expect(overlaps(kids[i]!, kids[j]!)).toBe(false);
    }
  });

  it("keeps a level close to the screen's shape, even a long chain or many loose cards", () => {
    const chain: LayoutInput = {
      boxes: Array.from({ length: 12 }, (_, i) => ({ id: `c${i}`, ...CARD })),
      edges: Array.from({ length: 11 }, (_, i) => ({ source: `c${i}`, target: `c${i + 1}` })),
      aspect: 1.25,
    };
    const loose: LayoutInput = { boxes: Array.from({ length: 30 }, (_, i) => ({ id: `l${i}`, ...CARD })), edges: [], aspect: 1.25 };
    for (const input of [chain, loose]) {
      const r = layoutLevel(input);
      const ratio = r.width / r.height;
      expect(ratio).toBeGreaterThan(0.5);
      expect(ratio).toBeLessThan(3.5);
    }
  });

  it("counts cards, containers' contents included", () => {
    expect(cardCount(level(10, 2))).toBe(8 + 5 + 6);
  });
});

describe("runLayout", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("runs small levels inline", async () => {
    const input = level(20);
    expect(await runLayout(input)).toEqual(layoutLevel(input));
    expect(lastRun.where).toBe("inline");
  });

  it(`runs levels of more than ${WORKER_THRESHOLD} cards in a worker, with the same result`, async () => {
    const posted: unknown[] = [];
    class FakeWorker {
      onmessage: ((e: MessageEvent) => void) | null = null;
      onerror: ((e: Event) => void) | null = null;
      postMessage(msg: { id: number; input: LayoutInput }) {
        posted.push(msg);
        // What layout.worker.ts does, answered asynchronously.
        queueMicrotask(() => this.onmessage?.({ data: { id: msg.id, result: layoutLevel(msg.input) } } as MessageEvent));
      }
      terminate() {}
    }
    vi.stubGlobal("Worker", FakeWorker);
    const input = level(230, 0);
    expect(cardCount(input)).toBeGreaterThan(WORKER_THRESHOLD);
    const result = await runLayout(input);
    expect(posted).toHaveLength(1);
    expect(lastRun.where).toBe("worker");
    expect(result).toEqual(layoutLevel(input));
  });
});
