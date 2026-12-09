import { afterEach, describe, expect, it, vi } from "vitest";
import { fileName, saveText, saveUrl } from "./download";
import { keep } from "./image";

describe("export helpers", () => {
  afterEach(() => vi.restoreAllMocks());

  it("makes a safe file name", () => {
    expect(fileName("rust-notes graph", "json")).toBe("rust-notes-graph.json");
    expect(fileName("../Étude/Notes!", "png")).toBe("tude-notes.png");
    expect(fileName("", "svg")).toBe("cairn.svg");
  });

  it("downloads through a link with the file name", () => {
    const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) {
      expect(this.download).toBe("x.png");
      expect(this.href).toContain("data:image/png");
    });
    saveUrl("data:image/png;base64,AAAA", "x.png");
    expect(click).toHaveBeenCalledOnce();
    expect(document.querySelector("a[download]")).toBeNull();
  });

  it("saves text as a blob", () => {
    let made: Blob | null = null;
    URL.createObjectURL = (b: Blob | MediaSource) => ((made = b as Blob), "blob:x");
    URL.revokeObjectURL = () => {};
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
    saveText('{"a":1}', "g.json");
    expect(made).not.toBeNull();
    expect(made!.type).toBe("application/json");
  });

  it("leaves the minimap and zoom buttons out of the picture", () => {
    const el = (cls: string) => Object.assign(document.createElement("div"), { className: cls });
    expect(keep(el("svelte-flow__minimap"))).toBe(false);
    expect(keep(el("svelte-flow__controls"))).toBe(false);
    const zoom = el("svelte-flow__panel bottom left");
    zoom.append(el("zoom"));
    expect(keep(zoom)).toBe(false);
    expect(keep(el("svelte-flow__panel top left"))).toBe(true);
    expect(keep(el("card"))).toBe(true);
    expect(keep(document.createTextNode("x"))).toBe(true);
  });
});
