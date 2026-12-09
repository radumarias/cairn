import { describe, expect, it } from "vitest";
import { Workspace } from "../../lib/workspace";
import { MODES, applyPersona, loadPersona, modeOf, personaFromHash, savePersona, tabOrder } from "./modes";

describe("mode table", () => {
  it("sets granularity, tab, edge detail and density per mode", () => {
    expect(MODES.map((m) => [m.id, m.granularity, m.tab, m.edges, m.density])).toEqual([
      ["overview", "files", "info", "hover", "roomy"],
      ["learn", "files", "tour", "labels", "normal"],
      ["deep", "symbols", "info", "full", "compact"],
    ]);
  });

  it("lists a mode's own tab first", () => {
    expect(tabOrder("learn")).toEqual(["tour", "info", "files"]);
    expect(tabOrder("overview")).toEqual(["info", "files", "tour"]);
    expect(tabOrder("deep")).toEqual(["info", "files", "tour"]);
  });
});

describe("applyPersona", () => {
  it("sets the mode's defaults, and the same mode again keeps what the reader changed", () => {
    const ws = new Workspace({ persona: "overview", tab: "info" });
    applyPersona(ws, "deep");
    expect([ws.persona, ws.granularity, ws.tab]).toEqual(["deep", "symbols", "info"]);
    applyPersona(ws, "learn");
    expect([ws.persona, ws.granularity, ws.tab]).toEqual(["learn", "files", "tour"]);
    ws.setTab("files");
    applyPersona(ws, "learn");
    expect(ws.tab).toBe("files");
    expect(modeOf("learn").label).toBe("Learn");
  });
});

describe("deep link and storage", () => {
  it("reads ?persona= and ignores anything else", () => {
    expect(personaFromHash("#/explore?persona=deep")).toBe("deep");
    expect(personaFromHash("#/explore?in=a&persona=overview")).toBe("overview");
    expect(personaFromHash("#/explore?persona=nope")).toBeNull();
    expect(personaFromHash("#/explore")).toBeNull();
  });

  it("keeps a mode per repository", () => {
    const store = new Map<string, string>();
    const storage = { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v) };
    savePersona("a", "deep", storage);
    savePersona("b", "overview", storage);
    expect(loadPersona("a", storage)).toBe("deep");
    expect(loadPersona("b", storage)).toBe("overview");
    expect(loadPersona("c", storage)).toBeNull();
    store.set("cairn.persona.d", "junk");
    expect(loadPersona("d", storage)).toBeNull();
    expect(loadPersona("a", null)).toBeNull();
  });
});
