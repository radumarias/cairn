import { describe, expect, it } from "vitest";
import { sample } from "../testing";
import { HEAD, layoutFlow, phaseOf, stepsOf } from "./flow";
import { besides } from "./near";
import { heldBy } from "./packages";
import { arrowBetween, boxHeight, fitHeld, slimHeight, stopOfBox } from "./picture";
import { scrollFor } from "./scroll";
import { placeStack, planStack, wireStack, wrapStack } from "./stack";

const stack = (parts: string, uses: string) => ({
  parts: parts.split(" ").map((id) => ({ id, title: id, summary: "", paths: [], words: [] })),
  uses: uses.split(" ").map((u) => ({ from: u.split(">")[0]!, to: u.split(">")[1]! })),
});

describe("a stack", () => {
  const plan = planStack(stack("core graph store cli", "cli>graph cli>store cli>core graph>core store>graph store>core"));

  it("puts a part under everything that uses it", () => {
    expect(plan.rows).toEqual([["cli"], ["store"], ["graph"], ["core"]]);
  });

  it("draws no arrow that follows from others, and still knows every use", () => {
    expect(plan.edges).toEqual(expect.arrayContaining([["cli", "store"], ["store", "graph"], ["graph", "core"]]));
    expect(plan.edges).toHaveLength(3);
    expect(plan.uses.get("cli")).toEqual(["graph", "store", "core"]);
    expect(plan.users.get("core")).toEqual(["cli", "graph", "store"]);
  });

  it("survives a circle and a part that nobody declared", () => {
    const p = planStack(stack("a b", "a>b b>a a>gone"));
    expect(p.rows.flat().sort()).toEqual(["a", "b"]);
    expect(p.uses.get("a")).toEqual(["b"]);
  });

  it("draws an arrow to each part of a circle, since none of them follows from the others", () => {
    const edges = (parts: string, uses: string) => planStack(stack(parts, uses)).edges.map((e) => e.join(">")).sort();
    // Everything after the first use of `cli` goes around: a, b, c and a again.
    expect(edges("cli a b c", "cli>a cli>b a>b b>c c>a")).toEqual(["a>b", "b>c", "c>a", "cli>a", "cli>b"]);
    // What `b` leads to only by way of `a` does not follow for `a`.
    expect(edges("a b c low", "a>b b>c c>a a>low")).toEqual(["a>b", "a>low", "b>c", "c>a"]);
  });

  it("keeps the boxes of a row apart and leads an arrow around the boxes between", () => {
    // `top` uses `low` directly, past a full row.
    const p = planStack(stack("top a b c low side", "top>a top>b top>c a>side b>side c>side top>low side>low"));
    const l = placeStack(p, 700, 500);
    for (const row of p.rows) {
      const xs = row.map((id) => l.at.get(id)!.x).sort((x, y) => x - y);
      xs.slice(1).forEach((x, i) => expect(x - xs[i]!).toBeGreaterThanOrEqual(l.w));
      expect(xs[0]).toBeGreaterThanOrEqual(0);
      expect(xs.at(-1)! + l.w).toBeLessThanOrEqual(700);
    }
    for (const wire of wireStack(p, l)) {
      expect(wire.d).toMatch(/^M[\d. ]+C/);
      expect(wire.d).not.toContain("NaN");
      expect(wire.y).toBeCloseTo(l.at.get(wire.to)!.y - 3);
    }
  });
});

describe("a stack of many parts", () => {
  const names = Array.from({ length: 14 }, (_, i) => `m${i}`);
  const wide = planStack(stack(`app ${names.join(" ")} core`, names.flatMap((n) => [`app>${n}`, `${n}>core`]).join(" ")));

  it("breaks a row that is too long, and keeps the parts under those that use them", () => {
    expect(wide.rows.map((r) => r.length)).toEqual([1, 14, 1]);
    const p = wrapStack(wide, 700);
    expect(p.rows.length).toBeGreaterThan(3);
    expect(p.rows.flat().sort()).toEqual(wide.rows.flat().sort());
    expect([p.rows[0], p.rows.at(-1)]).toEqual([["app"], ["core"]]);
    const l = placeStack(p, 700, 500);
    // Wide enough to say what a part does.
    expect(l.w).toBeGreaterThan(120);
    for (const wire of wireStack(p, l)) expect(wire.d).not.toContain("NaN");
  });

  it("keeps every arrow on the drawing, between the boxes of the rows it passes", () => {
    const l = placeStack(wrapStack(wide, 700), 700, 500);
    for (const wire of wireStack(wrapStack(wide, 700), l)) {
      const xs = [...wire.d.matchAll(/(-?[\d.]+) -?[\d.]+/g)].map((m) => Number(m[1]));
      expect(Math.min(...xs)).toBeGreaterThan(0);
      expect(Math.max(...xs)).toBeLessThan(700);
    }
  });

  it("draws an arrow that goes up from the top of its box to the bottom of the box it uses", () => {
    const at = new Map([
      ["a", { x: 100, y: 0 }],
      ["b", { x: 100, y: 100 }],
      ["c", { x: 100, y: 200 }],
    ]);
    const p = { rows: [["a"], ["b"], ["c"]], edges: [["c", "a"]] as [string, string][], uses: new Map(), users: new Map() };
    const [wire] = wireStack(p, { at, w: 124, h: 72, width: 400, height: 300 });
    expect(wire).toMatchObject({ from: "c", to: "a", up: true, y: 75 });
    expect(wire!.d.startsWith(`M${wire!.x} 75`)).toBe(true);
    // It passes b beside the box, not behind it, and ends at the top of c.
    expect(wire!.d).toMatch(/L(86|238) 176/);
    expect(wire!.d).toMatch(/ 200$/);
  });

  it("evens out what it breaks, and leaves alone what fits", () => {
    const lengths = wrapStack(wide, 700).rows.slice(1, -1).map((r) => r.length);
    expect(Math.max(...lengths) - Math.min(...lengths)).toBeLessThanOrEqual(1);
    expect(wrapStack(wide, 4000)).toBe(wide);
    // Before the drawing has a size, and on the narrowest screen.
    for (const w of [0, 60]) expect(wrapStack(wide, w).rows.flat()).toHaveLength(16);
  });
});

describe("a flow", () => {
  const cb = sample();
  const flow = cb.flow("answer")!;

  it("follows a way, and the usual one when the way is not known", () => {
    expect(stepsOf(flow, undefined).map((s) => s.id)).toEqual(flow.ways[0]!.steps);
    expect(stepsOf(flow, "gone").map((s) => s.id)).toEqual(flow.ways[0]!.steps);
    const other = flow.ways[1]!;
    expect(stepsOf(flow, other.id).map((s) => s.id)).toEqual(other.steps);
  });

  it("gives every step a row, and every stretch of the story a band around its rows", () => {
    const steps = stepsOf(flow, undefined);
    const l = layoutFlow(flow, steps, 800, 600);
    expect(l.rows.map((r) => r.step)).toEqual(steps);
    expect(l.rows[0]!.y).toBeGreaterThanOrEqual(HEAD);
    l.rows.slice(1).forEach((r, i) => expect(r.y - l.rows[i]!.y).toBeGreaterThanOrEqual(l.row));
    for (const b of l.bands) {
      expect(l.rows[b.first]!.y).toBeGreaterThan(b.top);
      expect(l.rows[b.last]!.y + l.row).toBeLessThanOrEqual(b.top + b.height + 4);
      expect(phaseOf(flow, l.rows[b.first]!.step.id)!.title).toBe(b.title);
    }
  });

  it("scrolls rather than squeezing the actors", () => {
    expect(layoutFlow(flow, flow.steps, 100, 300).width).toBe(3 * 74);
    expect(layoutFlow(flow, flow.steps, 900, 300)).toMatchObject({ width: 900, column: 300 });
  });
});

it("besides counts the links to each other file, the most first", () => {
  const cb = sample();
  const route = cb.symbol("router_router_route")!;
  const [store] = besides(cb, cb.from[route.i]!, "to", route.file);
  expect(store).toMatchObject({ file: { path: "src/store.rs" }, n: 2 });
  expect(store!.relations).toEqual({ Calls: 2 });
  expect(besides(cb, cb.from[route.i]!, "to", store!.file.i)).toEqual([]);
});

it("a box leads to the stop it opens, else to the first that tells it beside others", () => {
  const stops = [{ boxes: ["*"] }, { boxes: ["web", "mail"] }, { boxes: ["store"] }, { boxes: ["mail"] }];
  expect(stopOfBox(stops, "store")).toBe(2);
  expect(stopOfBox(stops, "mail")).toBe(3);
  expect(stopOfBox(stops.slice(0, 3), "mail")).toBe(1);
  expect(stopOfBox(stops, "nobody")).toBe(-1);
});

describe("arrows of the big picture", () => {
  const grid = { left: 0, unit: 100, row: () => 60, gap: 12, y: (r: number) => r * 72 };
  const box = (row: number, column: number, width = 1.5) => ({ row, column, width });

  it("go straight down between boxes that stand over each other", () => {
    expect(arrowBetween(box(0, 0, 6), box(1, 1.5), grid)).toEqual({ d: "M225 60V70", tip: "M220 64l5 6 5-6" });
  });

  it("bend from their own box to the other, and touch no third one", () => {
    // From the first of four to the third of four in the row below.
    expect(arrowBetween(box(0, 0), box(1, 3), grid).d).toBe("M112.5 60V66H337.5V70");
    expect(arrowBetween(box(0, 3), box(1, 0), grid).d).toBe("M337.5 60V66H112.5V70");
  });

  it("go up to a box above, and round to one in the same row", () => {
    expect(arrowBetween(box(1, 0), box(0, 0), grid)).toEqual({ d: "M75 72V62", tip: "M70 68l5-6 5 6" });
    expect(arrowBetween(box(0, 0), box(0, 1.5), grid)).toEqual({ d: "M112.5 60V66H187.5V62", tip: "M182.5 68l5-6 5 6" });
  });
});

describe("the height of a box", () => {
  it("has room for the lines of its title, its summary and its names", () => {
    const one = boxHeight("Chat", "", 200, 0);
    expect(boxHeight("Coding and Dashboards", "", 165, 0)).toBeGreaterThan(one);
    expect(boxHeight("Chat", "what it is good for", 200, 0)).toBeGreaterThan(one);
    expect(boxHeight("Chat", "", 200, 2) - boxHeight("Chat", "", 200, 1)).toBe(23);
  });

  it("is that of the title alone on a phone", () => {
    expect(slimHeight("Agents and Auth", 86)).toBe(4 + 3 * 17);
    expect(slimHeight("Main", 86)).toBe(4 + 17);
  });
});

describe("what a box holds", () => {
  const files = (...paths: string[]) => paths.map((path) => ({ path, category: path.endsWith(".json") ? ("config" as const) : path.includes("test") ? ("test" as const) : ("code" as const) }));
  const names = (held: Map<string, { name: string }[]>, id: string) => held.get(id)?.map((h) => h.name);

  it("is its packages, the larger first", () => {
    const held = heldBy(
      files("pkg/a/package.json", "pkg/a/one.ts", "pkg/b/package.json", "pkg/b/one.ts", "pkg/b/sub/two.ts", "pkg/c/package.json", "pkg/c/x.ts", "pkg/b/one.test.ts"),
      [
        { id: "left", paths: ["pkg/a/", "pkg/b/"] },
        { id: "right", paths: ["pkg/c/"] },
        { id: "you", paths: [] },
      ],
    );
    expect(held.get("left")).toEqual([
      { name: "b", path: "pkg/b/", files: 2 },
      { name: "a", path: "pkg/a/", files: 1 },
    ]);
    // One package is shown by what is in it.
    expect(names(held, "right")).toEqual(["x"]);
    expect(names(held, "you")).toEqual([]);
  });

  it("is the folders of a single package, and its files when it has none", () => {
    const paths = ["app/package.json", "app/src/main.ts", "app/src/chat/a.ts", "app/src/chat/b.ts", "app/src/auth/deep/c.ts", "lib/one.rs", "lib/two.rs"];
    const held = heldBy(files(...paths), [
      { id: "app", paths: ["app/"] },
      { id: "lib", paths: ["lib/"] },
    ]);
    expect(held.get("app")).toEqual([
      { name: "chat", path: "app/src/chat/", files: 2 },
      { name: "auth", path: "app/src/auth/", files: 1 },
    ]);
    expect(names(held, "lib")).toEqual(["one", "two"]);
  });

  it("goes to the box whose path fits best, and tells two of the same name apart", () => {
    const held = heldBy(files("a/core/package.json", "a/core/x.ts", "b/core/package.json", "b/core/y.ts", "b/web/package.json", "b/web/z.ts"), [
      { id: "all", paths: ["a/", "b/"] },
      { id: "web", paths: ["b/web/"] },
    ]);
    expect(names(held, "all")).toEqual(["a/core", "b/core"]);
    expect(names(held, "web")).toEqual(["z"]);
  });

  it("is cut to the lines there is room for, and says how many more there are", () => {
    const list = Array.from({ length: 30 }, (_, i) => ({ name: `package-${i}`, path: `p/${i}/`, files: 1 }));
    const all = fitHeld(list, 400, 99);
    expect(all.shown).toHaveLength(30);
    expect(all.more).toBe(0);
    const few = fitHeld(list, 400, 2);
    expect(few.lines).toBe(2);
    expect(few.shown.length).toBeGreaterThan(3);
    expect(few.shown.length + few.more).toBe(30);
    expect(fitHeld([], 400, 4)).toEqual({ shown: [], more: 0, lines: 0 });
    // The number of the others has a line, too, when a long name fills the last one.
    const long = [{ name: "a-very-long-name", path: "a", files: 1 }, ...list];
    expect(fitHeld(long, 130, 1)).toMatchObject({ lines: 2, more: 30 });
    // One name that is wider than the box is still shown.
    expect(fitHeld([{ name: "x".repeat(90), path: "", files: 1 }], 100, 1).shown).toHaveLength(1);
  });
});

describe("rows of different heights", () => {
  it("let an arrow leave and arrive at the edge of its box", () => {
    const tall = { left: 0, unit: 50, gap: 10, row: (r: number) => (r ? 100 : 40), y: (r: number) => (r ? 60 : 10) };
    const box = (row: number) => ({ row, column: 0, width: 2 });
    expect(arrowBetween(box(0), box(1), tall).d).toBe("M50 50V58");
    expect(arrowBetween(box(1), box(0), tall).d).toBe("M50 60V52");
  });
});

describe("scrolling to a box", () => {
  it("leaves alone what is in view and centres what is not", () => {
    expect(scrollFor({ scrollTop: 0, clientHeight: 400 }, 100, 172)).toBeNull();
    expect(scrollFor({ scrollTop: 0, clientHeight: 400 }, 500, 572)).toBe(336);
    expect(scrollFor({ scrollTop: 300, clientHeight: 400 }, 20, 92)).toBe(0);
    // What is taller than the pane is read from its top.
    expect(scrollFor({ scrollTop: 0, clientHeight: 400 }, 500, 1500)).toBe(488);
  });
});
