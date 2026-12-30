import { describe, expect, it } from "vitest";
import { ageOf, ahead, allOf, apply, between, facetsOf, hops, reach, route, usersInside, usersOf } from "./links";
import { sample } from "./testing";

const cb = sample();
const f = (path: string) => cb.file(path)!.i;
const [main, router, server, store, trip] = ["src/main.rs", "src/router.rs", "src/server.rs", "src/store.rs", "tests/roundtrip.rs"].map(f) as [number, number, number, number, number];

describe("facetsOf", () => {
  const facets = facetsOf(cb);
  const values = (id: string) => facets.find((g) => g.id === id)?.values.map((v) => [v.title, v.count]);

  it("lists only what this codebase has, with its numbers", () => {
    expect(values("category")).toEqual([["Code", 5], ["Tests", 1], ["Docs", 1]]);
    expect(values("sure")).toEqual([["Read from the code", 10], ["Worked out", 2]]);
    expect(values("kind")!.map(([t]) => t)).toEqual(expect.arrayContaining(["Functions", "Methods", "Traits and interfaces"]));
    for (const g of facets) expect(g.values.every((v) => v.count > 0)).toBe(true);
  });

  it("leaves out a group that has nothing to choose", () => {
    const plain = sample("written", (a) => {
      a.files.forEach((x) => {
        x.category = "code";
        x.changed_days = null;
      });
      a.links.confidence = a.links.confidence.map(() => 0);
    });
    expect(facetsOf(plain).map((g) => g.id)).not.toEqual(expect.arrayContaining(["category"]));
    expect(facetsOf(plain).map((g) => g.id)).not.toContain("age");
    expect(facetsOf(plain).map((g) => g.id)).not.toContain("sure");
  });

  it("takes a file git does not know apart from an old one", () => {
    expect(ageOf(cb.files[router]!)).toBe(0);
    expect(ageOf(cb.files[main]!)).toBe(2);
    expect(ageOf({ ...cb.files[main]!, changed: null })).toBe(3);
  });
});

describe("apply", () => {
  it("shows everything when nothing is hidden, and works it out once", () => {
    const all = allOf(cb);
    expect(all).toMatchObject({ files: 7, symbols: cb.symbols.length, links: cb.links.length, hidden: 0 });
    expect(allOf(cb)).toBe(all);
  });

  it("drops the links of a hidden file with it", () => {
    const s = apply(cb, { category: new Set(["test"]) });
    expect(s.file[trip]).toBe(false);
    expect(s.used[store]!.has(trip)).toBe(false);
    expect(s.links).toBeLessThan(cb.links.length);
    expect(s.hidden).toBe(1);
  });

  it("hides a file when none of its symbols is of a kind that is left", () => {
    const s = apply(cb, { kind: new Set(["test"]) });
    expect(s.file[trip]).toBe(false);
    // Nor has the README any.
    expect(s.file[f("README.md")]).toBe(false);
    expect(s.file[router]).toBe(true);
  });

  it("follows the groups for links", () => {
    expect(apply(cb, { sure: new Set([1]) }).links).toBe(10);
    const s = apply(cb, { relation: new Set(["Imports", "Uses a type"]) });
    expect(s.uses[main]!.get(server)).toMatchObject({ n: 1, relations: { Calls: 1 } });
  });
});

describe("chains", () => {
  const all = allOf(cb);

  it("finds what would notice a change, by distance", () => {
    expect([...reach(cb, all, { file: store })]).toEqual(expect.arrayContaining([[store, 0], [router, 1], [server, 2], [main, 3]]));
    expect([...reach(cb, all, { file: store }, 1).values()].every((d) => d <= 1)).toBe(true);
    // Only `route` calls `get`.
    const get = cb.symbol("store_memorystore_get")!;
    const [first] = [...reach(cb, all, { file: store, symbol: get.i })].filter(([, d]) => d === 1).map(([x]) => x);
    expect(first).toBe(router);
  });

  it("finds the shortest way there, else the way back, else none", () => {
    expect(route(all, main, store)).toEqual({ files: [main, server, router, store], forward: true });
    expect(route(all, store, main)).toEqual({ files: [store, router, server, main], forward: false });
    expect(route(all, f("README.md"), main)).toBeNull();
    expect(ahead(all, main).get(store)).toBe(3);
  });

  it("goes on from where the last step arrived when it can", () => {
    const steps = hops(cb, all, route(all, main, store)!);
    expect(steps.map((h) => [cb.symbols[h.out]!.name, cb.symbols[h.in]!.name])).toEqual([["main", "run"], ["handle", "route"], ["route", "get"]]);
    expect(steps.map((h) => h.goesOn)).toEqual([false, false, true]);
    // The other way round each step starts at what is used.
    const back = hops(cb, all, route(all, store, main)!);
    expect(back.map((h) => cb.symbols[h.out]!.name)[0]).toBe("get");
  });

  it("counts the links between two layers, both ways", () => {
    const [there, back] = between(cb, all, 0, 1);
    expect(there.pairs[0]).toMatchObject({ x: router, y: store });
    expect(there.n).toBe(there.pairs.reduce((n, p) => n + p.n, 0));
    expect(back.pairs.map((p) => [p.x, p.y])).toEqual(back.n ? [[trip, expect.any(Number)]] : []);
  });
});

describe("users of a symbol", () => {
  it("names each file once, and what uses it in its own file apart", () => {
    const at = (id: string) => cb.symbol(id)!.i;
    expect(usersOf(cb, at("store_memorystore_get")).map((e) => cb.symbols[e.from]!.name)).toEqual(["route"]);
    expect(usersInside(cb, at("server_handle")).map((e) => cb.symbols[e.from]!.name)).toEqual(["run"]);
    expect(usersInside(cb, at("store_memorystore_get"))).toEqual([]);
  });
});
