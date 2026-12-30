import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { sample, sized } from "../testing";
import CodeView from "./CodeView.svelte";

const TEXT = Array.from({ length: 400 }, (_, i) => `line ${i + 1}`).join("\n");
let unsize: () => void;
/** Tells the page that an element has another size. */
let resized: (target: Element) => void;

beforeEach(() => {
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(tell: (entries: { target: Element }[]) => void) {
        resized = (target) => tell([{ target }]);
      }
      observe() {}
      unobserve() {}
    },
  );
  vi.stubGlobal(
    "fetch",
    vi.fn(async (u: URL) => {
      const { pathname } = new URL(String(u), "http://x/");
      const body = pathname.endsWith("/ideas") ? { file: "x", marks: [] } : { file: "x", span: { start: 1, end: 400 }, total_lines: 400, text: TEXT };
      return new Response(JSON.stringify(body));
    }),
  );
  unsize = sized(900, 420);
});
afterEach(() => {
  unsize();
  vi.unstubAllGlobals();
});

it("brings the lines into view for a place, and not for another height", async () => {
  const cb = sample();
  const place = { file: "src/server.rs", span: { start: 300, end: 301 } };
  const { rerender } = render(CodeView, { cb, place });
  const box = screen.getByRole("region", { name: "Text of src/server.rs" });
  await waitFor(() => expect(box.scrollTop).toBeGreaterThan(290 * 21 - 420));
  const there = box.scrollTop;

  box.scrollTop = 0;
  await fireEvent.scroll(box);
  unsize();
  unsize = sized(900, 380);
  resized(box);
  await tick();
  expect(box.scrollTop).toBe(0);

  // The same place, asked for again.
  await rerender({ cb, place: { ...place } });
  expect(box.scrollTop).toBeGreaterThan(there - 100);
});
