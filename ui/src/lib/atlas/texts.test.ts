import { afterEach, expect, it, vi } from "vitest";
import { sample } from "./testing";
import { linesOf } from "./texts";

afterEach(() => vi.unstubAllGlobals());

/** Answers as the server does, with at most this many lines at a time. Returns the starts that were asked for. */
function serve(lines: string[], most: number, answered = (start: number) => start) {
  const starts: number[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (u: URL) => {
      starts.push(Number(u.searchParams.get("start")));
      const start = answered(starts.at(-1)!);
      const text = lines.slice(start - 1, start - 1 + most);
      return new Response(JSON.stringify({ file: "x", span: { start, end: start + text.length - 1 }, total_lines: lines.length, text: text.join("\n") }));
    }),
  );
  return starts;
}
const read = async () => {
  const cb = sample();
  return (await linesOf(cb, cb.files[0]!)).map((l) => l.map(([, t]) => t).join(""));
};

it("reads a file to its end when the server sends it in parts", async () => {
  const lines = Array.from({ length: 25 }, (_, i) => (i % 7 ? `let a = ${i};` : ""));
  const starts = serve(lines, 10);
  expect(await read()).toEqual(lines);
  expect(starts).toEqual([1, 11, 21]);
});

it("asks once for a file that comes whole, and does not go on when the answer is about other lines", async () => {
  let starts = serve(["a", "b"], 10);
  expect(await read()).toEqual(["a", "b"]);
  expect(starts).toEqual([1]);
  starts = serve(["a", "b", "c"], 1, () => 2);
  expect(await read()).toEqual(["b"]);
  expect(starts).toEqual([1]);
});
