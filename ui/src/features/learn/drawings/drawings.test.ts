import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Anchor, Chapter, Place } from "../../../lib/atlas/codebase";
import { sample, sized } from "../../../lib/atlas/testing";
import { faster, seconds, sum, waited } from "./bars/bars";
import { holds, linksOf, turned, weakest } from "./chain";
import type { Bar, BarsData, ChainData, DiskData, FieldsData, FormsData, GuardData, LifeData, LifeMove, PlayData, PlugData, TablesData } from "./data";
import Drawing from "./Drawing.svelte";
import { shown, splitLines, stays } from "./forms/forms";
import { drawingOf } from ".";
import { bend, openMoves, placeStates } from "./life";
import { compare } from "./ring";
import { inWords, opening, shorter } from "./say";
import { callsOf, grade } from "./sets";

const cb = sample();
const at = (file: string, start: number, end = start, node: string | null = null): Anchor => ({ file: `src/${file}`, span: { start, end }, node, note: null, confidence: null, score: null });
const RUN = at("server.rs", 8, 15, "server_run");
const HANDLE = at("server.rs", 18, 23, "server_handle");
const ROUTE = at("router.rs", 13, 21, "router_router_route");
const GET = at("store.rs", 17, 19, "store_memorystore_get");
const STORE = at("store.rs", 4, 9, "store_store");

let onshow: ReturnType<typeof vi.fn<(p: Place) => void>>;
let unsize: () => void;
beforeEach(() => {
  onshow = vi.fn();
  unsize = sized(800, 600);
  const text = Array.from({ length: 30 }, (_, i) => `line ${i + 1}`).join("\n");
  vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify({ file: "x", span: { start: 1, end: 30 }, total_lines: 30, text }))));
});
afterEach(() => {
  cleanup();
  unsize();
  vi.unstubAllGlobals();
});

interface Shared {
  /** What the chapter's drawing holds. */
  chapter?: unknown;
  stops?: { id: string; data: unknown }[];
  sheet?: boolean;
}
function draw(kind: string, data: unknown, { chapter, stops = [], sheet }: Shared = {}) {
  const c = { ...cb.chapter("start")!, drawing: chapter ? { kind, data: chapter } : null, stops: stops.map((s) => ({ ...cb.chapter("start")!.stops[0]!, id: s.id, drawing: { kind, data: s.data } })) } as Chapter;
  return render(Drawing, { cb, chapter: c, drawing: { kind, data }, onshow, sheet });
}
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const press = (name: string | RegExp) => fireEvent.click(button(name));
const text = (css: string) => document.querySelector(css)?.textContent?.replace(/\s+/g, " ").trim();
const texts = (css: string) => [...document.querySelectorAll(css)].map((e) => e.textContent!.replace(/\s+/g, " ").trim());

describe("small words", () => {
  it("writes numbers as words, shortens names and texts", () => {
    expect(inWords(4)).toBe("four");
    expect(inWords(21)).toBe("21");
    expect(shorter("abcdefghij", 8, 3, 3)).toBe("abc…hij");
    expect(shorter("abc", 8, 3, 3)).toBe("abc");
    expect(opening("one two three four", 11)).toBe("one two …");
  });
});

describe("a drawing", () => {
  it("is known by its kind, and only by a real one", () => {
    expect(drawingOf("chain")).toBeDefined();
    expect(drawingOf("hologram")).toBeUndefined();
    expect(drawingOf("constructor")).toBeUndefined();
    expect(drawingOf(undefined)).toBeUndefined();
  });

  it.each(["bars", "chain", "disk", "fields", "forms", "guard", "life", "play", "plug", "sets", "tables"])("says so when the data of %s cannot be drawn", (kind) => {
    draw(kind, {}, { chapter: {} });
    expect(screen.getByText(/This drawing cannot be shown/)).toBeInTheDocument();
  });

  it("draws the next one after one that cannot be drawn", async () => {
    const good = { kind: "chain", data: { nodes: [RUN, HANDLE] } };
    const r = render(Drawing, { cb, chapter: cb.chapter("start")!, drawing: good, onshow });
    await r.rerender({ drawing: { kind: "chain", data: {} } });
    expect(await screen.findByText(/This drawing cannot be shown/)).toBeInTheDocument();
    await r.rerender({ drawing: good });
    expect(await screen.findByRole("button", { name: /handle/ })).toBeInTheDocument();
    expect(screen.queryByText(/This drawing cannot be shown/)).not.toBeInTheDocument();
  });
});

describe("chain", () => {
  const data = { nodes: [RUN, HANDLE, ROUTE, GET] } satisfies ChainData;

  it("takes how sure each call is from the graph", () => {
    expect(linksOf(cb, [RUN, HANDLE, ROUTE, GET]).map((l) => [l.sure, l.score])).toEqual([[0, 1], [0, 1], [1, 0.8]]);
    // Not a call that the graph has, and a place that is gone.
    expect(linksOf(cb, [GET, RUN]).map((l) => l.sure)).toEqual([2]);
    expect(linksOf(cb, [RUN, null]).map((l) => l.sure)).toEqual([2]);
  });

  it("is as sure as its weakest link", () => {
    const [read, good, low, odd] = [{ sure: 0, score: 1 }, { sure: 1, score: 0.8 }, { sure: 1, score: 0.5 }, { sure: 2, score: 0.2 }] as const;
    expect(weakest([read, good, low, good])).toBe(2);
    expect(weakest([low, odd])).toBe(1);
    expect([read, good, low, odd].map(holds)).toEqual([true, true, false, false]);
    let l: { sure: number; score: number } = read;
    const round = Array.from({ length: 4 }, () => (l = turned(l)).sure);
    expect(round).toEqual([1, 1, 2, 0]);
  });

  it("changes a link with a click, and goes back to the code", async () => {
    draw("chain", data);
    expect(text(".verdict")).toBe("The chain is worked out, 0.80. Each link on its own could back a question.");
    await press(/^Link 1: read from the code/);
    await press(/^Link 1: worked out, 0.85/);
    expect(text(".verdict")).toMatch(/^The chain is worked out, 0.50. A question may not rest/);
    await press("As it is in the code");
    expect(text(".verdict")).toMatch(/0.80/);
    await press(/^MemoryStore::get/);
    expect(onshow).toHaveBeenCalledWith(GET);
  });

  it("offers several chains", async () => {
    draw("chain", { title: "Two", text: "Both", chains: [{ label: "Long", title: "", nodes: data.nodes }, { label: "Short", title: "", nodes: [RUN, HANDLE] }] } satisfies ChainData);
    expect(document.querySelectorAll(".cnode")).toHaveLength(4);
    await press("Short");
    expect(document.querySelectorAll(".cnode")).toHaveLength(2);
    expect(text(".verdict strong")).toBe("Every link was read from the code.");
  });
});

describe("sets", () => {
  it("takes the calls from the graph, and only those a question may rest on", () => {
    expect(callsOf(cb, ROUTE)).toEqual([
      { name: "get", file: cb.file("src/router.rs")!.i, line: 15 },
      { name: "put", file: cb.file("src/router.rs")!.i, line: 17 },
    ]);
    const unsure = sample("written", (a) => (a.links.score = a.links.score.map((n) => Math.min(n, 60))));
    expect(callsOf(unsure, ROUTE)).toEqual([]);
    expect(callsOf(cb, at("server.rs", 1))).toEqual([]);
  });

  it("lays the answer over what is right", () => {
    expect(grade(["b", "a"], ["d", "c"], ["a", "c"])).toEqual({ missed: ["b"], right: ["a"], wrong: ["c"], rest: ["d"] });
  });

  it("marks the answer as names are put in and taken out", async () => {
    draw("sets", { of: ROUTE, others: [RUN, null, HANDLE] });
    expect(text(".verdict")).toBe("Not correct yet. 1 missed, 1 wrong. Both have to be empty.");
    await press("put");
    await press("run");
    expect(text(".verdict")).toBe("Correct. Nothing is missed and nothing is wrong.");
    expect(texts(".rest .tok")).toEqual(["handle", "run"]);
    await press("router.rs:15");
    expect(onshow).toHaveBeenCalledWith({ file: "src/router.rs", span: { start: 15, end: 15 } });
  });
});

describe("plug", () => {
  const data: PlugData = {
    traits: [
      {
        of: STORE,
        text: "a place for values",
        methods: [{ name: "get", text: "Reads.", at: at("store.rs", 5) }, { name: "put", text: "Writes.", at: at("store.rs", 7) }],
        impls: [{ title: "In memory", at: at("store.rs", 12, 14), fills: [GET, null] }],
        also: ["Fake"],
        next: { title: "On disk", text: "your first change", stop: "start-line" },
      },
    ],
  };

  it("shows where each one fills a method in", async () => {
    draw("plug", data);
    expect(text(".ihead h3")).toBe("trait Store is a place for values");
    expect(text("button.impl span")).toBe("24 lines");
    await press(/^get/);
    expect(text("button.impl span")).toBe("lines 17 to 19");
    await press(/^In memory/);
    expect(onshow).toHaveBeenLastCalledWith(GET);
    // One that does not fill the method in leads to itself.
    await press(/^put/);
    await press(/^In memory/);
    expect(onshow).toHaveBeenLastCalledWith(data.traits[0]!.impls[0]!.at);
    expect(screen.getByRole("link", { name: "your first change" })).toHaveAttribute("href", "#/learn/start-line");
    expect(text(".plug > .small")).toBe("In the same folder Fake fills it in too. It stands in where there is nothing real to run.");
  });

  it("does not link to a stop that is not there", () => {
    draw("plug", { traits: [{ ...data.traits[0], also: undefined, next: { ...data.traits[0]!.next, stop: "gone" } }] });
    expect(screen.queryByRole("link")).toBeNull();
    expect(text(".impl.open")).toBe("On disk?your first change");
  });
});

describe("play", () => {
  const step = (id: string, from: string, to: string) => ({ id, from, to, message: `m${id}`, text: `Text ${id}.`, at: HANDLE });
  const data: PlayData = {
    choice: "The second one",
    count: "Calls",
    actors: [{ id: "a", title: "A" }, { id: "b", title: "B" }],
    steps: [step("1", "a", "b"), step("2", "b", "b"), step("3", "b", "a"), step("4", "b", "a")],
    ways: [
      { id: "x", title: "Same", heading: "One way", steps: ["1", "2", "3"], counts: { "1": 0, "2": 1 } },
      { id: "y", title: "Other", heading: "Another way", steps: ["1", "2", "4", "3"], counts: { "2": 1, "4": 2 } },
    ],
  };

  it("counts on the way, and goes back to where the ways part", async () => {
    draw("play", data);
    expect(text(".count")).toBe("Calls: 0");
    await press("Next step");
    await press("Next step");
    expect(text(".count")).toBe("Calls: 1");
    expect(text(".ihead p")).toBe("Text 3.");
    expect(button("Next step")).toBeDisabled();
    await press("Other");
    expect(text(".ihead")).toMatch(/^Another way Text 2\./);
    await press("Next step");
    expect(text(".count")).toBe("Calls: 2");
    await press("See the code of this step");
    expect(onshow).toHaveBeenCalledWith(HANDLE);
  });
});

describe("life", () => {
  const move = (from: string, to: string, more: Partial<LifeMove> = {}): LifeMove => ({ from, to, label: `${from} to ${to}`, said: `Went to ${to}`, at: HANDLE, ...more });
  const data: LifeData = {
    title: "A life",
    text: "Nothing yet.",
    start: "missing",
    states: [
      { id: "missing", title: "Missing", text: "none", column: 0, row: 1 },
      { id: "writing", title: "Being written", text: "runs", column: 1, row: 0 },
      { id: "fresh", title: "Fresh", text: "shown", column: 2, row: 1 },
      { id: "stale", title: "Stale", text: "old", column: 1, row: 2 },
    ],
    moves: [
      move("missing", "writing"),
      move("writing", "fresh"),
      move("writing", "missing", { fails: true, before: "fresh", label: "Fails" }),
      move("writing", "stale", { fails: true, after: "fresh", label: "Fails" }),
      move("fresh", "stale"),
      move("stale", "writing"),
    ],
  };

  it("opens the moves that fit what has been", () => {
    expect(openMoves(data.moves, "writing", ["missing"]).map((m) => m.to)).toEqual(["fresh", "missing"]);
    expect(openMoves(data.moves, "writing", ["missing", "fresh"]).map((m) => m.to)).toEqual(["fresh", "stale"]);
  });

  it("keeps the states apart, wide and narrow", () => {
    for (const w of [340, 900]) {
      const m = placeStates(data.states, w, 300);
      const spots = data.states.map((s) => m.at.get(s.id)!);
      for (const [i, a] of spots.entries()) {
        expect(a[0]).toBeGreaterThanOrEqual(0);
        expect(a[0] + m.w).toBeLessThanOrEqual(w);
        expect(a[1] + m.h).toBeLessThanOrEqual(300);
        for (const b of spots.slice(i + 1)) expect(Math.abs(a[0] - b[0]) >= m.w || Math.abs(a[1] - b[1]) >= m.h).toBe(true);
      }
      for (const q of data.moves) expect(bend(m, q.from, q.to, w < 560)!.d).not.toContain("NaN");
      expect(bend(m, "missing", "gone", false)).toBeNull();
    }
    // Narrow: clockwise from the top left.
    const at = placeStates(data.states, 340, 300).at;
    expect(at.get("missing")![1]).toBe(at.get("writing")![1]);
    expect(at.get("fresh")![0]).toBe(at.get("writing")![0]);
    expect(at.get("stale")![1]).toBe(at.get("fresh")![1]);
  });

  it("follows the buttons and keeps a log", async () => {
    draw("life", data);
    expect(text(".state.now strong")).toBe("Missing");
    await press("missing to writing");
    await press("Fails");
    expect(text(".state.now strong")).toBe("Missing");
    await press("missing to writing");
    await press("writing to fresh");
    await press("fresh to stale");
    await press("stale to writing");
    await press("Fails");
    expect(text(".ihead p")).toBe("Went to stale. old.");
    expect(document.querySelectorAll(".log li")).toHaveLength(4);
    await fireEvent.click(screen.getAllByRole("button", { name: "see the line" })[0]!);
    expect(onshow).toHaveBeenCalledWith(HANDLE);
    await press("Start over");
    expect(text(".ihead p")).toBe("Nothing yet.");
  });
});

describe("guard", () => {
  const data: GuardData = {
    of: at("router.rs", 5, 7, "router_router"),
    by: ROUTE,
    title: "Add a field",
    fields: [{ name: "store" }, { name: "cache", skip: true }],
    added: "owner",
    says: { whole: "names all", broken: "does not compile", quiet: "nobody noticed", counts: "it counts now", ignored: "ignored" },
    forms: { whole: "let Router { … } = a;", each: "a.store == b.store" },
    hush: "No error.",
    ask: "Does it count?",
    yes: "It counts",
    no: "It does not",
    error: ["error[E0027]", "missing field"],
  };

  it("breaks when every field is named, and stays quiet field by field", async () => {
    draw("guard", data);
    expect(texts(".guard section:last-child .tok")).toEqual(["store", "cache: _"]);
    await press("Add a field, owner");
    expect(text(".ihead p")).toBe("does not compile");
    expect(document.querySelector(".err")!.textContent).toBe("error[E0027]\nmissing field");
    await press("It does not");
    expect(texts(".guard section:last-child .tok")).toEqual(["store", "cache: _", "owner: _"]);
    await press("Field by field");
    expect(text(".hush")).toBe("No error.");
    expect(text(".ihead p")).toBe("nobody noticed");
    await press("Take it out again");
    await press("See the function");
    expect(onshow).toHaveBeenCalledWith(ROUTE);
  });
});

describe("fields", () => {
  const data: FieldsData = {
    of: STORE,
    first: { when: "Before", from: "graphify", says: "All there is." },
    second: { when: "After", from: "Cairn", says: "Filled in {n}." },
    fields: [{ name: "id", text: "The id.", from: "first", at: at("store.rs", 5) }, { name: "doc", text: "The `doc`.", from: "second", at: null }],
    samples: [{ title: "One", name: "get", values: [["a", "a"], [null, "Reads."]] }, { title: "Two", name: "put", values: [["b", "b"], [null, null]] }],
  };

  it("shows a value before and after", async () => {
    draw("fields", data);
    expect(text(".ihead p")).toBe("Filled in 1 empty field.");
    expect(texts(".fr span")).toEqual(["a", "Reads."]);
    await press("Before");
    expect(texts(".fr span")).toEqual(["a", "None"]);
    await press("Two");
    await press("After");
    expect(text(".ihead p")).toBe("Filled in 0 empty fields.");
    await press(/^id/);
    expect(onshow).toHaveBeenLastCalledWith(data.fields[0]!.at);
    await press(/^doc/);
    expect(onshow).toHaveBeenLastCalledWith(STORE);
  });
});

describe("bars", () => {
  const bar = (id: string, who: Bar["who"]): Bar => ({ id, title: `Do ${id}`, text: `What ${id} does.`, who, at: HANDLE });
  const data: BarsData = {
    done: "Ready after {t}",
    who: { other: "graphify", own: "Cairn", later: "later" },
    bars: [bar("scan", "other"), bar("load", "own"), bar("plan", "own"), bar("warm", "later")],
    starts: [
      { id: "cold", title: "Cold", text: "First time.", runs: 5, times: [[900, 800, 950], [100, 90, 110], [200, 150, 250], [200, 1, 2]] },
      { id: "hot", title: "Warm", text: "Again.", runs: 9, times: [[100, 1, 2], [100, 1, 2], [200, 1, 2], [200, 1, 2]] },
    ],
  };
  const stops = [
    { id: "s1", data: { show: "where", title: "Where", first: "load" } },
    { id: "s2", data: { show: "whatif", title: "What if", text: "Click.", own: "All of ours", first: "load", start: "hot" } },
    { id: "s3", data: { show: "twice", title: "Twice", text: "The same.", start: "hot", drop: "plan", keep: "warm", before: "**Plan** is thrown away.", after: "Built once." } },
  ];

  it("adds up what is waited for", () => {
    const times = [900, 100, 200, 200];
    expect(sum(data.bars, times, waited)).toBe(1200);
    expect(faster(data.bars, times, 2, (b) => b.id === "scan")).toEqual([450, 100, 200, 200]);
    expect(faster(data.bars, times, 0, (b) => b.id === "scan")[0]).toBe(0);
    expect([seconds(994), seconds(995), seconds(1249)]).toEqual(["994 ms", "1.0 s", "1.2 s"]);
  });

  it("where: tells about a bar in each start", async () => {
    draw("bars", stops[0]!.data, { chapter: data, stops });
    expect(text(".printed")).toBe("Ready after 1.2 s");
    expect(text(".told2 p")).toBe("Do load, 100 ms. What load does. Between 90 ms and 110 ms in 5 runs.");
    await press(/^Warm/);
    expect(text(".printed")).toBe("Ready after 400 ms");
    await press(/^Do scan/);
    expect(text(".told2 strong")).toBe("Do scan, 100 ms.");
  });

  it("whatif: what is left when one bar gets shorter", async () => {
    draw("bars", stops[1]!.data, { chapter: data, stops });
    expect(text(".verdict")).toBe("400 ms becomes 350 ms. Even if it were free, you would still wait 300 ms, which is 1.33 times as fast at most.");
    await press("All of ours");
    await press("Free");
    expect(text(".verdict")).toBe("400 ms becomes 100 ms. That is the ceiling. Everything else is still there.");
    await press("As it is");
    expect(text(".verdict")).toBe("400 ms, as measured. All of ours take 75 percent of it.");
    await press(/^Do warm/);
    expect(text(".verdict")).toMatch(/^Nobody waits for that step/);
  });

  it("twice: leaves one of two out", async () => {
    draw("bars", stops[2]!.data, { chapter: data, stops });
    expect(text(".verdict")).toBe("Plan is thrown away.");
    await press("Leave out the first one");
    expect(text(".verdict")).toBe("400 ms becomes 200 ms. Built once.");
    expect(document.querySelectorAll(".ghost2")).toHaveLength(1);
  });

  it("shows on the page of the chapter what its first stop shows", () => {
    draw("bars", data, { chapter: data, stops, sheet: true });
    expect(text(".ihead h3")).toBe("Where");
  });
});

describe("disk", () => {
  const data: DiskData = {
    title: "Files",
    root: "you/",
    safe: "Your code is safe.",
    files: [
      { id: "a", name: "a/", who: "Cairn", git: "no", text: "The graph.", lose: "Some time.", holds: [{ name: "graph.json", text: "Links." }], at: HANDLE },
      { id: "b", name: "b.toml", who: "You", git: "maybe", text: "Settings.", lose: "Your choices.", optional: true, at: null },
    ],
  };

  it("says what is lost with a file, and puts it back", async () => {
    draw("disk", data);
    await press("Where it is written");
    expect(onshow).toHaveBeenCalledWith(HANDLE);
    await press(/^b.toml/);
    expect(screen.queryByRole("button", { name: "Where it is written" })).toBeNull();
    await press("Delete it");
    expect(text(".ihead p")).toBe("1 of 2 deleted. Your code is safe.");
    expect(text(".lost")).toBe("What you lose: Your choices.");
    await press("Put it back");
    expect(text(".fcard")).toMatch(/Settings\. Only there if somebody uses it\./);
  });
});

describe("tables", () => {
  const data: TablesData = {
    title: "Tables",
    text: "Do something.",
    tables: [
      { name: "lesson", text: "A lesson", at: HANDLE, columns: [{ name: "id", text: "The id.", key: true, from: "an id" }, { name: "text", text: "The text." }], rows: [["a_very_long_name_of_a_symbol", "x"]] },
      { name: "note", text: "A note", at: null, columns: [{ name: "body", text: "The words." }], rows: [] },
    ],
    acts: [
      { title: "Ask", text: "One row.", table: "lesson", rows: true },
      { title: "Write", text: "Nothing happens.", table: "note" },
      { title: "Rename", text: "The id is old.", breaks: "an id" },
    ],
    note: "No rule.",
  };

  it("fills a table, and marks it when its ids are no longer right", async () => {
    draw("tables", data);
    expect(texts(".empty2")).toHaveLength(2);
    await press("Rename");
    expect(document.querySelector(".tb.lost")).toBeNull();
    await press("Ask");
    expect(texts(".rows2 code")).toEqual(["a_very_lon…_a_symbol", "x"]);
    await press("Write");
    expect(document.querySelector(".tb.hot h4 code")).toHaveTextContent("note");
    expect(texts(".empty2")).toHaveLength(1);
    await press("Rename");
    expect(text(".tb.lost h4 code")).toBe("lesson");
    await fireEvent.pointerEnter(button("text"));
    expect(text(".told3")).toBe("text: The text.");
    expect(document.querySelector(".tb.lost")).toBeNull();
  });
});

describe("ring", () => {
  it("holds the picture against the links of the graph", () => {
    const pairs = compare(cb);
    // Tests are not part of the picture; the client has nothing in the code, but a reason.
    expect(pairs.map((p) => [p.id, p.n, p.kind])).toEqual([["server store", 4, "both"], ["client server", 0, "why"]]);
    const [way] = pairs[0]!.ways;
    expect(way).toMatchObject({ from: "server", to: "store", n: 4 });
    expect(way!.relations[0]).toEqual(["Calls", 2]);
    // One place for a file, a call before an import.
    expect(way!.first).toHaveLength(new Set(way!.first.map((p) => p.file)).size);
    expect(way!.first[0]).toEqual({ file: "src/router.rs", span: { start: 15, end: 15 } });
    expect(compare(cb)).toBe(pairs);
  });

  it("knows links the picture does not show, and boxes that only touch", () => {
    const change = sample("written", (_, t) => {
      const p = t.picture!;
      p.boxes[2]!.row = 4;
      p.boxes.push({ ...p.boxes[0]!, id: "idle", title: "Idle", row: 5 });
      p.arrows = [];
      p.unseen = [];
    });
    expect(compare(change).map((p) => [p.id, p.kind])).toEqual([["server store", "code"], ["client server", "touch"], ["idle store", "touch"]]);
  });

  it("turns between the drawing and the code", async () => {
    draw("ring", { order: ["client", "server"], first: ["client", "server"] });
    expect(text(".ihead p")).toBe("1 pair is in both, 0 are only in the code.");
    expect(document.querySelectorAll(".rb")).toHaveLength(3);
    expect(text(".said2 p")).toBe("Server and Store in both");
    await press("router.rs:15");
    expect(onshow).toHaveBeenCalledWith({ file: "src/router.rs", span: { start: 15, end: 15 } });
    await fireEvent.change(screen.getByRole("combobox", { name: "Two boxes to look at" }), { target: { value: "client server" } });
    expect(text(".said2")).toMatch(/only in the drawing Real, but not a link between two names in the code: The client writes/);
    await press("The drawing");
    expect(texts(".seam").sort()).toEqual(["0", "4"]);
    expect(text(".said2 p")).toBe("Client and Server only in the drawing");
    await press("Server and Store: 4 links");
    expect(text(".said2 p")).toBe("Server and Store in both");
  });

  it("is a list on a narrow page", async () => {
    unsize();
    unsize = sized(340, 500);
    draw("ring", { order: [] });
    const list = within(screen.getByRole("list"));
    expect(list.getAllByRole("button").map((b) => b.textContent)).toEqual(["Server and Store4", "Client and Servernone"]);
    expect(document.querySelector(".rb")).toBeNull();
  });
});

describe("forms", () => {
  const data: FormsData = {
    of: HANDLE,
    names: [{ id: "source", title: "Text" }, { id: "entry", title: "Entry" }, { id: "node", title: "Node" }, { id: "path", title: "Place" }, { id: "prompt", title: "Message" }, { id: "answer", title: "Answer" }, { id: "row", title: "Row" }, { id: "lesson", title: "Lesson" }, { id: "odd", title: "Odd" }],
    who: { first: "graphify", second: "Cairn", both: "both" },
    source: { text: "Six lines.", asks: [{ question: "Who calls it?", answer: "Not here." }, { question: "What does it call?", answer: "Line {line} says so.", line: at("server.rs", 21) }] },
    entry: { fields: [["id", "server_handle"], ["community", 3], ["source_location", "L18"]], gaps: ["kind"], callers: 1, calls: [{ name: "route", confidence: "INFERRED", score: 0.85, at: at("server.rs", 21) }] },
    node: { fields: [{ name: "id", value: "server_handle", from: "first" }, { name: "kind", value: "function", from: "second" }, { name: "span", value: "18 to 23", from: "both" }], callers: 3 },
    path: { title: "pebble", steps: ["a.rs", "b.rs", "c.rs"], at: 2, before: 0, question: { of: "route", options: ["a.rs", "c.rs"], answer: 1, at: at("router.rs", 13) } },
    prompt: { size: 1234, rules: ["Short.", `Long ${"word ".repeat(40)}end.`], facts: [{ name: "name", value: "handle", from: "first" }, { name: "defined in", value: "src/server.rs, lines 18-23", from: "both" }] },
    answer: { sentences: [{ text: "It answers.", lines: [at("server.rs", 19)] }, { text: "It sorts.", lines: [at("store.rs", 5)] }], kept: [0], swap: at("server.rs", 21), wrong: "It sorts nothing.", note: "By hand." },
    row: { key: [{ name: "slot_id", title: "Which one", text: "The id.", value: "server_handle", other: "server_run" }, { name: "content_hash", title: "For this code", text: "The print.", value: "1", other: "2" }], bytes: 640 },
    lesson: { edit: { at: at("server.rs", 21), text: "    changed();" } },
  };
  const stops = data.names.slice(0, 8).map((n) => ({ id: `f-${n.id}`, data: { show: n.id } }));
  const form = (show: string) => draw("forms", { show }, { chapter: data, stops });

  it("lets a citation stand only on lines that were shown", () => {
    expect(shown(HANDLE, at("server.rs", 18))).toBe(true);
    expect(shown(HANDLE, at("server.rs", 24))).toBe(false);
    expect(shown(HANDLE, at("store.rs", 18))).toBe(false);
    expect(shown(HANDLE, null)).toBe(false);
    expect(stays(HANDLE, [])).toBe(false);
    expect(stays(HANDLE, [at("server.rs", 18), at("store.rs", 1)])).toBe(false);
    expect(splitLines("a/b.rs, lines 3-9")).toEqual(["a/b.rs, lines ", "3-9"]);
    expect(splitLines("a, b")).toBeNull();
  });

  it("leads to the stop of another form, and leaves out a form it does not know", async () => {
    location.hash = "";
    form("node");
    expect(screen.queryByRole("button", { name: /Odd/ })).toBeNull();
    expect(button(/Node/)).toHaveAttribute("aria-current", "step");
    await press(/Answer/);
    expect(location.hash).toBe("#/learn/f-answer");
  });

  it("changes the form in place on the page of the chapter", async () => {
    draw("forms", data, { chapter: data, stops, sheet: true });
    expect(text(".form h3")).toBe("The node in Cairn's memory");
    await press(/Row/);
    expect(text(".form h3")).toBe("Will the saved lesson be found?");
  });

  it("source: asks the text", async () => {
    form("source");
    await waitFor(() => expect(texts(".tl")).toContain("21line 21"));
    expect(document.querySelectorAll(".tl")).toHaveLength(6);
    expect(text(".reply")).toBe("It can answer one of these two.");
    await press("What does it call?");
    expect(text(".reply.yes")).toBe("Line 21 says so.");
    expect(text(".tl.lit")).toBe("21line 21");
    await press("Who calls it?");
    expect(text(".reply.no")).toBe("Not here.");
    await press("Line 19 in the file");
    expect(onshow).toHaveBeenCalledWith({ file: "src/server.rs", span: { start: 19, end: 19 } });
  });

  it("entry: what graphify wrote", () => {
    form("entry");
    expect(texts(".json p")).toEqual(["{", '"id": "server_handle"', '"community": 3', '"source_location": "L18"', "}", "kindnot there"]);
    expect(text(".linksay")).toBe("The link to route says line 21 and that it was worked out, with a score of 0.85. See the line");
  });

  it("node: before and after", async () => {
    form("node");
    expect(text(".ihead p")).toBe("2 of 3 fields are Cairn's own work.");
    expect(texts(".nrows dd").at(-1)).toBe("3, of which 2 worked out by Cairn");
    await press("Before");
    expect(texts(".nrows dd")).toEqual(["server_handle", "unknown", "line 18", "1"]);
  });

  it("path: the question of the stop", async () => {
    form("path");
    expect(text(".ihead")).toBe("A tour of pebble, three stops handle is met at stop 3, together with its file.");
    await press("a.rs");
    expect(text(".pquiz .small")).toMatch(/^No link/);
    await press("c.rs");
    expect(text(".pquiz .small")).toBe("Correct. The link says so, on line 13.");
  });

  it("prompt: the whole message, long rules on request", async () => {
    form("prompt");
    expect(text(".ihead p")).toMatch(/about 1200 characters/);
    expect(texts(".fact")).toEqual(["- name: handle", "- defined in: src/server.rs, lines 18-23"]);
    expect(text(".rules li:last-child")).toMatch(/word … more$/);
    await press("more");
    expect(text(".rules li:last-child")).toMatch(/end\. less$/);
  });

  it("answer: the reader checks, then the rule does", async () => {
    form("answer");
    await fireEvent.click(screen.getAllByRole("button", { name: "Throw out" })[1]!);
    await press("Check it the way Cairn does");
    expect(text(".ihead p")).toBe("One stays. The last one points at a file that the agent never saw.");
    expect(text(".verdict p")).toBe("You and Cairn agree. The rule looks at one thing: was that line among the six?");
    await press("What if it had cited line 21?");
    expect(text(".verdict p")).toMatch(/^It gets through, and it is wrong. It sorts nothing./);
    await press("Check it again yourself");
    expect(screen.getAllByRole("button", { name: "Throw out" })).toHaveLength(2);
  });

  it("row: found only when every part is the same", async () => {
    form("row");
    expect(text(".verdict")).toMatch(/^Found. All two parts are the same./);
    await press(/For this code/);
    expect(text(".verdict p")).toBe("Not found. The print. Cairn knows that there is an older lesson, shows that one, and says so.");
    await press(/Which one/);
    expect(text(".verdict p")).toBe("Not found. 2 parts are different. Nothing is saved for this, so your agent is asked.");
    await press("The same as before");
    expect(text(".verdict strong")).toBe("Found.");
  });

  it("lesson: an edit makes it stale", async () => {
    form("lesson");
    await waitFor(() => expect(texts(".tl")).toContain("21line 21"));
    await press("Edit line 21");
    expect(text(".tl.new")).toBe("21 changed();");
    expect(text(".badge2")).toBe("The code changed after this was written.");
    await press("Write it again");
    expect(text(".count")).toBe("Agent calls so far: 2");
    expect(document.querySelector(".lcard.stale")).toBeNull();
    await press("Undo the edit");
    expect(texts(".tl")).toContain("21line 21");
  });
});
