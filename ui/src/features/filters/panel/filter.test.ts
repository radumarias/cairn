import { describe, expect, it } from "vitest";
import { emptyFilter, isActive, keepsCard, keepsEdge, parseQuery, tally, toGraphFilter, toggled, writeQuery } from "./filter";

describe("filter", () => {
  it("asks for the categories that are not hidden, and for none when nothing is hidden", () => {
    expect(toGraphFilter(emptyFilter(), []).categories).toEqual([]);
    const f = toGraphFilter({ ...emptyFilter(), kinds: ["function"] }, ["docs", "test"]);
    expect(f.categories).toEqual(["code", "config", "infra", "data"]);
    expect(f.kinds).toEqual(["function"]);
    // Every list is written: the server refuses a request that leaves one out.
    expect(Object.keys(f).sort()).toEqual(["areas", "categories", "complexities", "confidences", "kinds"]);
  });

  it("is active when anything narrows the graph", () => {
    expect(isActive(emptyFilter(), [])).toBe(false);
    expect(isActive(emptyFilter(), ["docs"])).toBe(true);
    expect(isActive({ ...emptyFilter(), areas: ["a"] }, [])).toBe(true);
  });

  it("toggles a value in and out of a list", () => {
    expect(toggled(["a"], "b")).toEqual(["a", "b"]);
    expect(toggled(["a", "b"], "a")).toEqual(["b"]);
  });

  it("round-trips through the query string and keeps other parameters", () => {
    const f = { kinds: ["function", "method"] as const, complexities: ["complex"] as const, areas: ["area:x"], confidences: ["EXTRACTED"] as const };
    const q = writeQuery("?mock=a&kind=old", { kinds: [...f.kinds], complexities: [...f.complexities], areas: f.areas, confidences: [...f.confidences] }, ["docs"]);
    expect(new URLSearchParams(q).get("mock")).toBe("a");
    expect(new URLSearchParams(q).getAll("kind")).toEqual(["function", "method"]);
    const back = parseQuery(q);
    expect(back.filter).toEqual({ kinds: ["function", "method"], complexities: ["complex"], areas: ["area:x"], confidences: ["EXTRACTED"] });
    expect(back.hidden).toEqual(["docs"]);
    expect(writeQuery(q, emptyFilter(), [])).toBe("?mock=a");
    expect(writeQuery("?kind=x", emptyFilter(), [])).toBe("");
  });

  it("drops values it does not know when reading the URL", () => {
    const { filter, hidden } = parseQuery("?cx=simple,huge&conf=NOPE&hide=docs,secret");
    expect(filter.complexities).toEqual(["simple"]);
    expect(filter.confidences).toEqual([]);
    expect(hidden).toEqual(["docs"]);
    expect(parseQuery("?kind=function,bogus&kind=nope").filter.kinds).toEqual(["function"]);
    // Every category hidden is ignored.
    expect(parseQuery("?hide=code,config,docs,infra,data,test").hidden).toEqual([]);
  });

  it("keeps a value with a comma whole", () => {
    const q = writeQuery("", { ...emptyFilter(), areas: ["area:mod:a,b"] }, []);
    expect(parseQuery(q).filter.areas).toEqual(["area:mod:a,b"]);
  });

  it("keeps and fades cards by what the filter says about them", () => {
    const f = { ...emptyFilter(), kinds: ["function" as const], complexities: ["simple" as const] };
    const sym = { id: "s", level: "symbol", kind: "function", complexity: "simple" as const };
    expect(keepsCard(f, sym)).toBe(true);
    expect(keepsCard(f, { ...sym, kind: "struct" })).toBe(false);
    expect(keepsCard(f, { ...sym, complexity: null })).toBe(false);
    // A module is not graded and has no kind: the filter says nothing about it.
    expect(keepsCard(f, { id: "m", level: "module", kind: "module", complexity: null })).toBe(true);
    expect(keepsCard(f, { ...sym, folded: [] })).toBe(true);
    // A file is a node of kind `file`, as the export reads it.
    const file = { id: "f", level: "file", kind: "file", complexity: null };
    expect(keepsCard({ ...emptyFilter(), kinds: ["function"] }, file)).toBe(false);
    expect(keepsCard({ ...emptyFilter(), kinds: ["file"] }, file)).toBe(true);
    // Areas are not graded: a complexity filter leaves them be.
    expect(keepsCard({ ...emptyFilter(), complexities: ["complex"] }, { id: "area:1", level: "area", kind: "area", complexity: null })).toBe(true);
    const a = { ...emptyFilter(), areas: ["area:1"] };
    expect(keepsCard(a, { id: "area:2", level: "area", kind: "area", complexity: null })).toBe(false);
    expect(keepsCard(a, { id: "area:1", level: "area", kind: "area", complexity: null })).toBe(true);
  });

  it("keeps edges by confidence", () => {
    expect(keepsEdge(emptyFilter(), { confidence: "AMBIGUOUS" })).toBe(true);
    const f = { ...emptyFilter(), confidences: ["EXTRACTED" as const] };
    expect(keepsEdge(f, { confidence: "INFERRED" })).toBe(false);
    expect(keepsEdge(f, { confidence: "EXTRACTED" })).toBe(true);
  });

  it("tallies values and skips empty ones", () => {
    expect([...tally(["a", "b", "a", null, undefined])]).toEqual([["a", 2], ["b", 1]]);
  });
});
