import { describe, expect, it } from "vitest";
import { paint } from "./paint";

describe("paint", () => {
  it("colours each language and keeps every line", () => {
    const told = (text: string, path: string) => paint(text, path).map((l) => l.filter(([cls]) => cls).map(([cls, t]) => `${cls} ${t}`));
    expect(told("#[derive(Debug, Clone)]\n#[cfg(any(a, b))] fn", "a.rs")).toEqual([["k-meta #[derive(Debug, Clone)]"], ["k-meta #[cfg(any(a, b))]", "k-key fn"]]);
    expect(told("#[a[0]]\n#[x]", "a.rs")).toEqual([["k-meta #[a[0]]"], ["k-meta #[x]"]]);
    expect(told("[package]\n\n  name = \"x\"\n- run: go\n-flag: 1", "a.yml")).toEqual([["k-meta [package]"], [], ["k-key   name", 'k-str "x"'], ["k-key - run"], ["k-key -flag", "k-num 1"]]);
    expect(told("a { font-size: 2px }", "a.css")).toEqual([["k-type font-size", "k-num 2px"]]);
    expect(told("# A\n\n- b [c](d)", "a.md")).toEqual([["k-key # A"], [], ["k-num - ", "k-meta ](d)"]]);
  });

  it.each([
    ["blank lines", "a.go", "\n"],
    ["blank lines of a page", "a.md", "\n"],
    ["attributes without an end", "a.rs", "#[[a]"],
    ["one long word", "a.css", "a"],
    ["links without an end", "a.md", "]("],
  ])("is quick on a file of nothing but %s", (_, path, part) => {
    // As much as the server sends at a time. This took minutes.
    const text = part.repeat((256 * 1024) / part.length);
    const from = performance.now();
    expect(paint(text, path)).toHaveLength(text.split("\n").length);
    expect(performance.now() - from).toBeLessThan(3000);
  });
});
