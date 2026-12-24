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

  it("goes over the lines of a comment or a string, and past one that is never closed", () => {
    const told = (text: string, path: string) => paint(text, path).map((l) => l.filter(([cls]) => cls).map(([cls, t]) => `${cls} ${t}`));
    expect(told('/* a\nb */ r#"x"y\n"# "\\"z"', "a.rs")).toEqual([["k-com /* a"], ["k-com b */", 'k-str r#"x"y'], ['k-str "#', 'k-str "\\"z"']]);
    expect(told("`a\\`\n` if <!-- b\n-->", "a.ts")).toEqual([["k-str `a\\`"], ["k-str `", "k-key if", "k-com <!-- b"], ["k-com -->"]]);
    expect(told('b"""a\n""" \'\' if', "a.py")).toEqual([['k-str b"""a'], ['k-str """', "k-str ''", "k-key if"]]);
    expect(told("/* fn\nfn", "a.rs")).toEqual([["k-key fn"], ["k-key fn"]]);
  });

  it.each([
    ["blank lines", "a.go", "\n"],
    ["blank lines of a page", "a.md", "\n"],
    ["attributes without an end", "a.rs", "#[[a]"],
    ["one long word", "a.css", "a"],
    ["links without an end", "a.md", "]("],
    ["comments without an end", "a.html", "<!--"],
    ["comments of another language without an end", "a.ml", "(*"],
    ["raw strings without an end", "a.rs", 'r#"'],
    ["strings without an end", "a.rs", '\\"'],
    ["templates without an end", "a.ts", "\\`"],
  ])("is quick on a file of nothing but %s", (_, path, part) => {
    // As much as the server sends at a time. This took minutes.
    const text = part.repeat((256 * 1024) / part.length);
    const from = performance.now();
    expect(paint(text, path)).toHaveLength(text.split("\n").length);
    expect(performance.now() - from).toBeLessThan(3000);
  });
});
