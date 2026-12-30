import { describe, expect, it } from "vitest";
import { sample } from "../../../lib/atlas/testing";
import { find } from "./find";

describe("find", () => {
  const cb = sample();
  const names = (text: string) => {
    const f = find(cb, text);
    return { lessons: f.lessons.map((x) => x.stop.id), files: f.files.map((x) => x.path), symbols: f.symbols.map((x) => x.full) };
  };

  it("finds lessons, files and symbols, the best fit first", () => {
    const store = names("store");
    // Begins with it, then a word that does, then the rest.
    expect(store.symbols.slice(0, 2)).toEqual(["Store", "MemoryStore"]);
    expect(store.files).toEqual(["src/store.rs"]);
    expect(store.lessons).toContain("start-store");
    expect(names("  ROUTE ").symbols[0]).toBe("Router::route");
  });

  it("puts the chapters that go deeper behind the others", () => {
    const { lessons } = names("line");
    expect(lessons.slice(0, 2).sort()).toEqual(["answer-parse", "start-line"]);
    expect(names("route").lessons.slice(-2).every((id) => id.startsWith("g-"))).toBe(true);
  });

  it("finds a file by its folder, and nothing for nothing", () => {
    expect(names("tests/").files).toEqual(["tests/roundtrip.rs"]);
    expect(names(" ")).toEqual({ lessons: [], files: [], symbols: [] });
    expect(names("zzz")).toEqual({ lessons: [], files: [], symbols: [] });
  });

  it("keeps each list short", () => {
    const f = find(cb, "e");
    expect([f.lessons.length <= 5, f.files.length <= 6, f.symbols.length <= 7]).toEqual([true, true, true]);
  });
});
