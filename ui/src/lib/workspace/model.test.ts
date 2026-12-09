import { describe, expect, it } from "vitest";
import { CATEGORIES, initialState, isShown, reduce, scopeOf, type Crumb, type WorkspaceState } from "./model";

const crumb = (id: string, level: Crumb["level"], node: string | null = null): Crumb => ({ id, level, label: id, node });
const TRAIL: Crumb[] = [
  crumb("repo", "repo"),
  crumb("area:serving", "area"),
  crumb("mod:src", "module"),
  crumb("file:src/router.rs", "file", "router_rs"),
  crumb("sym:router_router", "symbol", "router_router"),
  crumb("sym:router_router_route", "symbol", "router_router_route"),
];
const selected = (over: Partial<WorkspaceState> = {}) =>
  initialState({ selection: "router_router_route", trail: TRAIL, ...over });

describe("initial state", () => {
  it("starts on Start here with nothing selected, the Info tab and no filter", () => {
    expect(initialState()).toEqual({
      view: "start",
      selection: null,
      trail: [],
      persona: "learn",
      granularity: "files",
      hidden: [],
      tool: "select",
      tab: "info",
    });
  });
});

describe("selection", () => {
  it("selecting a node opens the Info tab and keeps only the root until the breadcrumb is resolved", () => {
    const s = reduce(selected({ tab: "files" }), { type: "select", node: "other" });
    expect(s.selection).toBe("other");
    expect(s.tab).toBe("info");
    expect(s.trail.map((c) => c.id)).toEqual(["repo"]);
  });

  it("selecting a node already on the breadcrumb cuts back to it at once", () => {
    const s = reduce(selected(), { type: "select", node: "router_rs" });
    expect(s.trail.at(-1)!.id).toBe("file:src/router.rs");
    expect(s.trail).toHaveLength(4);
  });

  it("clearing the selection from outside keeps only the root", () => {
    const s = reduce(selected(), { type: "select", node: null });
    expect(s.selection).toBeNull();
    expect(s.trail.map((c) => c.id)).toEqual(["repo"]);
  });

  it("the same selection again changes nothing, not even the tab the reader chose", () => {
    const before = selected({ tab: "files" });
    expect(reduce(before, { type: "select", node: "router_router_route" })).toBe(before);
    const none = initialState({ trail: TRAIL.slice(0, 3) });
    expect(reduce(none, { type: "select", node: null })).toBe(none);
  });

  it("a resolved breadcrumb applies only to the node still selected", () => {
    const s = selected();
    const late = reduce(s, { type: "trail", trail: [crumb("x", "repo")], for: "someone-else" });
    expect(late).toBe(s);
    const fresh = reduce(s, { type: "trail", trail: TRAIL.slice(0, 2), for: "router_router_route" });
    expect(fresh.trail).toHaveLength(2);
  });
});

describe("breadcrumb", () => {
  it("up goes one level and selects what that level stands for", () => {
    let s = reduce(selected(), { type: "up" });
    expect(s.trail.at(-1)!.id).toBe("sym:router_router");
    expect(s.selection).toBe("router_router");
    s = reduce(s, { type: "up" });
    expect(s.selection).toBe("router_rs");
    s = reduce(s, { type: "up" });
    // A module stands for no node: nothing is selected, the module is the scope.
    expect(s.selection).toBeNull();
    expect(scopeOf(s.trail)!.id).toBe("mod:src");
    s = reduce(reduce(s, { type: "up" }), { type: "up" });
    expect(s.trail.map((c) => c.id)).toEqual(["repo"]);
  });

  it("up at the root clears a selection, then does nothing", () => {
    const s = reduce(initialState({ trail: [TRAIL[0]!], selection: "x" }), { type: "up" });
    expect(s.selection).toBeNull();
    expect(reduce(s, { type: "up" })).toBe(s);
    const empty = initialState();
    expect(reduce(empty, { type: "up" })).toBe(empty);
  });

  it("jump cuts the breadcrumb back to a step", () => {
    const s = reduce(selected(), { type: "jump", index: 1 });
    expect(s.trail.map((c) => c.level)).toEqual(["repo", "area"]);
    expect(s.selection).toBeNull();
    expect(reduce(s, { type: "jump", index: 1 })).toBe(s);
    expect(reduce(s, { type: "jump", index: 9 })).toBe(s);
    expect(reduce(s, { type: "jump", index: -1 })).toBe(s);
  });

  it("drill goes one level down", () => {
    const top = initialState({ trail: [TRAIL[0]!], tab: "files" });
    const area = reduce(top, { type: "drill", crumb: TRAIL[1]! });
    expect(area.trail).toHaveLength(2);
    expect(area.selection).toBeNull();
    expect(area.tab).toBe("files");
    const file = reduce(area, { type: "drill", crumb: TRAIL[3]! });
    expect(file.selection).toBe("router_rs");
    expect(file.tab).toBe("info");
  });

  it("the scope is the deepest step that is not a symbol", () => {
    expect(scopeOf(TRAIL)!.id).toBe("file:src/router.rs");
    expect(scopeOf([])).toBeNull();
  });
});

describe("view, persona, granularity, tool and tab", () => {
  it("each sets its field and leaves the state alone when it is already set", () => {
    const s = initialState();
    const cases = [
      [{ type: "view", view: "map" }, "view", "map"],
      [{ type: "persona", persona: "deep" }, "persona", "deep"],
      [{ type: "granularity", granularity: "symbols" }, "granularity", "symbols"],
      [{ type: "tool", tool: "path" }, "tool", "path"],
      [{ type: "tab", tab: "tour" }, "tab", "tour"],
    ] as const;
    for (const [action, field, value] of cases) {
      const next = reduce(s, action);
      expect(next[field]).toBe(value);
      expect(reduce(next, action)).toBe(next);
    }
    // The input is never changed.
    expect(s).toEqual(initialState());
  });
});

describe("category filter", () => {
  it("toggles categories in a stable order and shows all again", () => {
    let s = reduce(initialState(), { type: "toggle-category", category: "test" });
    s = reduce(s, { type: "toggle-category", category: "config" });
    expect(s.hidden).toEqual(["config", "test"]);
    expect(isShown(s, "config")).toBe(false);
    expect(isShown(s, "code")).toBe(true);
    s = reduce(s, { type: "toggle-category", category: "test" });
    expect(s.hidden).toEqual(["config"]);
    s = reduce(s, { type: "show-all-categories" });
    expect(s.hidden).toEqual([]);
    expect(reduce(s, { type: "show-all-categories" })).toBe(s);
    expect(CATEGORIES.every((c) => isShown(s, c))).toBe(true);
  });
});

describe("location", () => {
  it("applies the view and the selection the URL names", () => {
    const s = reduce(initialState(), { type: "location", location: { view: "map", node: "a" } });
    expect(s.view).toBe("map");
    expect(s.selection).toBe("a");
  });

  it("leaves out what the URL does not say", () => {
    const s = initialState({ view: "trace", selection: "a" });
    expect(reduce(s, { type: "location", location: {} })).toBe(s);
    expect(reduce(s, { type: "location", location: { node: "b" } }).view).toBe("trace");
    expect(reduce(s, { type: "location", location: { view: "start" } }).selection).toBe("a");
    expect(reduce(s, { type: "location", location: { node: null } }).selection).toBeNull();
  });
});
