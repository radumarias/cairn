import { describe, expect, it } from "vitest";
import { lineOf, placeOf, samePlace } from "./codebase";
import { sample } from "./testing";

describe("Codebase", () => {
  const cb = sample();
  const file = (path: string) => cb.file(path)!;

  it("sorts files, symbols and links into place", () => {
    expect(cb.files.map((f) => f.path)).toContain("src/router.rs");
    expect(cb.layers.map((l) => l.files.length).reduce((a, b) => a + b)).toBe(cb.files.length);
    expect(cb.groups.flatMap((g) => g.files.map((f) => f.i)).sort()).toEqual(cb.files.map((f) => f.i));
    const get = cb.symbol("store_memorystore_get")!;
    expect(get.full).toBe("MemoryStore::get");
    expect(cb.into[get.i]!.map((e) => cb.symbols[e.from]!.name)).toEqual(["route"]);
    expect(cb.from[get.i]).toEqual([]);
  });

  it("reads the ends of a link: symbols from 0 up, files below 0", () => {
    const [run] = cb.symbols.filter((s) => s.name === "run");
    expect(cb.fileOf(run!.i)).toBe(file("src/server.rs").i);
    expect(cb.fileOf(-1 - file("src/store.rs").i)).toBe(file("src/store.rs").i);
  });

  it("gives a link one of three levels of trust", () => {
    const route = cb.symbol("router_router_route")!;
    expect(cb.from[route.i]!.map((e) => [cb.relations[e.relation], e.sure, e.score])).toEqual([
      ["Calls", 1, 0.8],
      ["Calls", 1, 0.8],
    ]);
    expect(cb.from[cb.symbol("router_router")!.i]!.map((e) => [cb.relations[e.relation], e.sure])).toEqual([["Uses a type", 0]]);
  });

  it("divides a flow that nobody divided where it enters another layer", () => {
    const phases = (change?: Parameters<typeof sample>[1]) => sample("written", change).flow("g-request-flow")!.phases;
    expect(phases()).toEqual([
      { title: "server and router", steps: ["a", "b", "c", "d"] },
      { title: "store and tests", steps: ["e"] },
    ]);
    // Not when all of it is in one layer, nor when every step is in another one.
    expect(phases((a) => a.files.forEach((f) => (f.layer = 0)))).toEqual([]);
    expect(phases((_, t) => t.flows[1]!.ways[0]!.steps.splice(1, 3))).toEqual([]);
    expect(cb.flow("answer")!.phases.map((p) => p.title)).toEqual(["Getting in", "Finding it"]);
  });

  it("names a file by as much of its path as it takes", () => {
    const many = sample("written", (a) => {
      a.files[1]!.path = "a/src/lib.rs";
      a.files[2]!.path = "b/src/lib.rs";
      a.files[3]!.path = "b/src/load/mod.rs";
    });
    expect(many.files.slice(1, 5).map((f) => f.short)).toEqual(["a/src/lib.rs", "b/src/lib.rs", "load/mod.rs", "server.rs"]);
    expect(many.files.slice(1, 5).map((f) => f.tile)).toEqual(["lib.rs", "lib.rs", "load/mod.rs", "server.rs"]);
  });

  it("finds stops, chapters, routes and flows", () => {
    expect(cb.main.map((c) => c.id)).toEqual(["start", "answer", "parts"]);
    expect(cb.aside.map((c) => c.id)).toEqual(["g-request", "g-core"]);
    expect(cb.stops.get("answer-back")).toMatchObject({ index: 1, chapter: { id: "answer" } });
    expect(cb.inTrail.get(file("src/server.rs").i)).toEqual(expect.arrayContaining(["start-line", "answer-parse"]));
    expect(cb.routeStops("quick")).toEqual(["start-line", "answer-parse"]);
    expect(cb.routeStops("all")).toBeNull();
    expect(cb.routeStops("gone")).toBeNull();
    expect(cb.flow("answer")?.title).toBe("A read");
    expect(cb.flow("gone")).toBeUndefined();
  });

  it("writes a place the short way", () => {
    const get = cb.symbol("store_memorystore_get")!;
    const place = placeOf(cb, get);
    expect(cb.label(place)).toBe("MemoryStore::get");
    expect(cb.spot(place)).toBe("store.rs:17");
    expect(cb.spot(place, true)).toBe("store.rs:17 to 19");
    expect(cb.spot(lineOf(cb, get.file, 0))).toBe("store.rs");
    // A file that the atlas does not have keeps its own name.
    expect(cb.spot({ file: "gone.rs", span: null })).toBe("gone.rs");
    expect(samePlace(place, { ...place, node: null })).toBe(true);
    expect(samePlace(place, lineOf(cb, get.file, 17))).toBe(false);
  });
});
