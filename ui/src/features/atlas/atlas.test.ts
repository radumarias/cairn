import { describe, expect, it } from "vitest";
import { usesText } from "../../lib/atlas/labels";
import { allOf, apply, between, facetsOf, hops, only, reach, route, toggled } from "../../lib/atlas/links";
import { sample } from "../../lib/atlas/testing";
import { aheadText, coloursOf, examplePath, filtered, folderOf, layerUses, matching, pairOf, reachText, stepPlace } from "./atlas";

const cb = sample();
const all = allOf(cb);
const file = (path: string) => cb.file(path)!.i;
const layer = (title: string) => cb.layers.find((l) => l.title === title)!.i;

describe("filters", () => {
  const facets = facetsOf(cb);
  const categories = facets.find((g) => g.id === "category")!;

  it("list only what the codebase has, and no group with one value", () => {
    expect(categories.values.map((v) => [v.title, v.count])).toEqual([
      ["Code", 5],
      ["Tests", 1],
      ["Docs", 1],
    ]);
    const plain = facetsOf(sample("written", (a) => a.files.forEach((f) => ((f.category = "code"), (f.changed_days = null)))));
    expect(plain.map((g) => g.id)).not.toContain("category");
    expect(plain.map((g) => g.id)).not.toContain("age");
  });

  it("hide a value and show it again, or leave only one", () => {
    const hidden = toggled({}, "category", "test");
    expect([...hidden.category!]).toEqual(["test"]);
    expect(filtered(cb, hidden).files).toBe(cb.files.length - 1);
    expect(filtered(cb, toggled(hidden, "category", "test"))).toBe(all);
    expect([...only({}, categories, "docs").category!].sort()).toEqual(["code", "test"]);
  });

  it("colour by the last change only where git knows it", () => {
    expect(coloursOf(cb).map((c) => c.value)).toEqual(["category", "level", "read", "age"]);
    expect(coloursOf(sample("written", (a) => a.files.forEach((f) => (f.changed_days = null)))).map((c) => c.value)).not.toContain("age");
  });
});

describe("what is said about links", () => {
  it("counts what a change would touch", () => {
    expect(reachText(reach(cb, all, { file: file("src/store.rs") }))).toBe("2 files use it directly, 2 more within two further steps.");
    expect(reachText(new Map([[0, 0]]))).toBe("No other file uses it, so a change stays here.");
  });

  it("counts what can be reached", () => {
    expect(aheadText(new Map([[0, 0]]))).toBe("It uses no other file, so nothing can be reached from here.");
    expect(
      aheadText(
        new Map([
          [0, 0],
          [1, 1],
          [2, 2],
          [3, 3],
        ]),
      ),
    ).toBe("You can reach 3 files from here: 1 in one step, 1 in two, 1 further on. The dim ones cannot be reached.");
  });

  it("names the two kinds of link with the most of them", () => {
    expect(usesText({ Imports: 1, Calls: 3, "Uses a type": 2 })).toBe("calls ×3, uses a type ×2");
  });

  it("adds up the links between layers, both ways", () => {
    const server = layer("server and router");
    const store = layer("store and tests");
    expect(layerUses(cb, all, server).uses.map(([l]) => l)).toEqual([store]);
    expect(layerUses(cb, all, store).used.map(([l]) => l)).toEqual([server]);
    const n = layerUses(cb, all, server).uses[0]![1];
    const two = between(cb, all, server, store);
    expect(two[0].n).toBe(n);
    const pair = pairOf(server, store, two);
    expect(pair.lines.every((l) => l.back === (cb.files[l.x]!.layer === store))).toBe(true);
    expect([...pair.on].every((f) => [server, store].includes(cb.files[f]!.layer))).toBe(true);
  });
});

describe("the way between two files", () => {
  it("has a place in the code for each step, and one for the end", () => {
    const chain = route(all, file("src/main.rs"), file("src/store.rs"))!;
    const steps = hops(cb, all, chain);
    for (let k = 0; k < steps.length; k++) expect(stepPlace(cb, steps, k)).toMatchObject({ file: cb.files[chain.files[k]!]!.path });
    expect(stepPlace(cb, steps, steps.length).file).toBe("src/store.rs");
  });

  it("offers an example made from this codebase", () => {
    const [from, to] = examplePath(cb, all)!;
    expect(cb.files[from]!.path).toBe("src/main.rs");
    expect(route(all, from, to)!.files.length).toBeGreaterThan(2);
    // Nothing to offer once every link is hidden.
    expect(examplePath(cb, apply(cb, { relation: new Set(cb.relations) }))).toBeNull();
  });
});

describe("the list of files", () => {
  const at = (paths: string[]) => folderOf(paths.map((path, i) => ({ ...cb.files[0]!, i, path, name: path.split("/").at(-1)! })));

  it("joins folders that hold nothing else", () => {
    const root = at(["a/b/c/one.rs", "a/b/c/two.rs", "a/b/d/e/three.rs", "top.md"]);
    expect(root.n).toBe(4);
    expect(root.files.map((f) => f.name)).toEqual(["top.md"]);
    expect(root.folders.map((d) => [d.name, d.n])).toEqual([["a/b", 3]]);
    expect(root.folders[0]!.folders.map((d) => [d.name, d.path])).toEqual([
      ["c", "a/b/c"],
      ["d/e", "a/b/d/e"],
    ]);
  });

  it("finds a file by part of its path, those whose name starts with it first", () => {
    expect(matching(cb.files, "ma", 7).map((f) => f.path)).toEqual(["src/main.rs"]);
    expect(matching(cb.files, " SR ", 2)).toHaveLength(2);
    expect(matching(cb.files, "r", 7)[0]!.path).toBe("README.md");
  });
});
