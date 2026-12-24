import { describe, expect, it } from "vitest";
import marks from "../../../../fixtures/trails/marks.json";
import { bare, linkWords, pieces, unpinned } from "./text";

describe("pieces", () => {
  it("cuts code, strong and the numbers of places out of a text", () => {
    expect(pieces("Run `x` **now** {1}, then stop.")).toEqual([
      { t: "text", text: "Run " },
      { t: "code", text: "x" },
      { t: "text", text: " " },
      { t: "strong", text: "now" },
      // The comma stays on the line of its number.
      { t: "pin", n: 1, tail: "," },
      { t: "text", text: " then stop." },
    ]);
  });

  it("finds the numbers that the server finds", () => {
    for (const { text, numbers } of marks) expect(pieces(text).flatMap((p) => (p.t === "pin" ? [p.n] : [])), text).toEqual(numbers);
  });

  it("knows code and numbers in strong text", () => {
    expect(pieces("**The `store` {1}**")).toEqual([
      { t: "strong", text: "The " },
      { t: "code", text: "store" },
      { t: "pin", n: 1, tail: "" },
    ]);
    expect(bare("**The `store` {1}** waits {2}.")).toBe("The store waits.");
  });

  it("keeps two numbers with a comma between them apart", () => {
    expect(pieces("a {1}, {2}.").filter((p) => p.t === "pin")).toEqual([{ t: "pin", n: 1, tail: "," }, { t: "pin", n: 2, tail: "." }]);
  });

  it("never makes markup of what a file says", () => {
    const text = "<img src=x onerror=alert(1)> [a](javascript:alert(1)) {12} ` **";
    expect(pieces(text)).toEqual([{ t: "text", text }]);
  });

  it("leaves a zero in braces, which stands for no place", () => {
    expect(pieces("Fills {0} in.")).toEqual([{ t: "text", text: "Fills {0} in." }]);
  });

  it("is quick on a text of nothing but blanks", () => {
    // As much as a trail file can hold. This took minutes.
    const text = `a${" ".repeat(1024 * 1024)}b`;
    const from = performance.now();
    expect(pieces(text)).toEqual([{ t: "text", text }]);
    expect(bare(text)).toBe(text);
    expect(performance.now() - from).toBeLessThan(1000);
  });
});

describe("linkWords", () => {
  const says = { store: ["the store", "store"], server: ["the server"] };

  it("is quick on a text of nothing but code and names", () => {
    const from = performance.now();
    linkWords(["` x a` ".repeat(150_000)], { a: ["a"] });
    expect(performance.now() - from).toBeLessThan(2000);
  });

  it("marks the first time a part is named, the longest words first", () => {
    const [a, b] = linkWords(["The store and the server.", "The store again."], says);
    expect(a!.words.map((w) => [a!.text.slice(w.from, w.to), w.key])).toEqual([["The store", "store"], ["the server", "server"]]);
    expect(b!.words).toEqual([]);
  });

  it("marks whole words, and code only when it is the name itself", () => {
    const marked = (text: string) => linkWords([text], { core: ["core", "`cairn-core`"] })[0]!.words.map((w) => text.slice(w.from, w.to));
    expect(marked("scores of cores")).toEqual([]);
    expect(marked("core-like")).toEqual([]);
    expect(marked("`cairn-core` holds the types")).toEqual(["`cairn-core`"]);
    expect(marked("`use core::fmt`")).toEqual([]);
  });

  it("never cuts a strong text in two", () => {
    const cut = (text: string) => pieces(linkWords([text], says)[0]!);
    expect(cut("Ask **the server** first.")).toEqual([
      { t: "text", text: "Ask " },
      { t: "word", key: "server", pieces: [{ t: "strong", text: "the server" }] },
      { t: "text", text: " first." },
    ]);
    // Within a longer one it is not marked, and the next time it is.
    expect(cut("**Ask the server first**, then the server waits.")).toEqual([
      { t: "strong", text: "Ask the server first" },
      { t: "text", text: ", then " },
      { t: "word", key: "server", pieces: [{ t: "text", text: "the server" }] },
      { t: "text", text: " waits." },
    ]);
  });

  it("treats the words of a file as words, not as a pattern", () => {
    expect(linkWords(["a (b) c"], { x: [".*", "(b)"] })[0]!.words).toEqual([{ from: 2, to: 5, key: "x" }]);
    expect(linkWords(["abc"], { x: [""] })[0]!.words).toEqual([]);
  });

  it("becomes a piece that holds pieces", () => {
    expect(pieces(linkWords(["Ask `cairn-core` {1}."], { core: ["`cairn-core`"] })[0]!)).toEqual([
      { t: "text", text: "Ask " },
      { t: "word", key: "core", pieces: [{ t: "code", text: "cairn-core" }] },
      { t: "pin", n: 1, tail: "." },
    ]);
  });
});

it("bare and unpinned", () => {
  expect(bare("Run `x` **now** {1}.")).toBe("Run x now.");
  expect(unpinned("Run `x` {1}.")).toBe("Run `x`.");
  expect(bare("`{1}` is code, {0} is text {2}")).toBe("{1} is code, {0} is text");
});
