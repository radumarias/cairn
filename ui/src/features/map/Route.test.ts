import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import repo from "../../../../fixtures/api/getRepo.json";
import type { MapApi } from "./data";
import confidence, { CONFIDENCE_COLORS } from "./overlays/confidence";
import type { MapRenderer, RendererEvents, RendererFactory, Transition } from "./renderer";
import Route from "./Route.svelte";
import type { StyledFrame } from "./style";
import { synthetic, syntheticApi } from "./testing/synthetic";
import { parseMapHash } from "./url";

interface Fake {
  factory: RendererFactory;
  shown: { frame: StyledFrame; transition: Transition; focus: string | null }[];
  restyled: StyledFrame[];
  events: () => RendererEvents;
}

function fakeRenderer(): Fake {
  let events: RendererEvents | null = null;
  const fake: Fake = {
    shown: [],
    restyled: [],
    events: () => events!,
    factory: (_c, e) => {
      events = e;
      const r: MapRenderer = {
        show: async (frame, transition, focus) => void fake.shown.push({ frame, transition, focus }),
        restyle: (frame) => void fake.restyled.push(frame),
        reveal: () => {},
        destroy: () => {},
      };
      return r;
    },
  };
  return fake;
}

const at = (hash: string) => history.replaceState(null, "", hash);
const listbox = () => screen.getByRole("listbox");
const options = () => within(listbox()).getAllByRole("option");
const selected = () => within(listbox()).queryByRole("option", { selected: true });
const level = () => screen.getByTestId("map-level").textContent;
const here = () => parseMapHash(location.hash);

function mount(api: MapApi = syntheticApi(synthetic()), fake = fakeRenderer()) {
  render(Route, { api, renderer: fake.factory, overlays: [confidence] });
  return fake;
}

beforeEach(() => at("#/map"));

describe("map", () => {
  it("shows at most nine areas at the top of a graph of about 1,600 nodes", async () => {
    const s = synthetic();
    expect(s.nodeCount).toBeGreaterThan(1500);
    const fake = mount(syntheticApi(s));
    await waitFor(() => expect(options().length).toBeGreaterThan(0));
    expect(options().length).toBeLessThanOrEqual(9);
    expect(level()).toMatch(/Level 1 of 4: Areas/);
    await waitFor(() => expect(fake.shown).toHaveLength(1));
    expect(fake.shown[0]!.frame.nodes.size).toBeLessThanOrEqual(9);
    expect(screen.getByRole("option", { name: /4 more areas/ })).toBeInTheDocument();
  });

  it("draws the fixture's two areas", async () => {
    const api: MapApi = {
      repo: async () => structuredClone(repo) as never,
      hierarchy: async () => Promise.reject(new Error("unused")),
      node: async () => Promise.reject(new Error("unused")),
    };
    mount(api);
    await waitFor(() => expect(options()).toHaveLength(2));
    expect(options()[0]).toHaveTextContent("server and router");
  });

  it("restores the level and selection from a deep link to a node", async () => {
    at("#/map?node=m03_f2_s5");
    const fake = mount();
    await waitFor(() => expect(selected()).toHaveTextContent("s5()"));
    expect(level()).toMatch(/Level 4 of 4: Symbols/);
    expect(here()).toEqual({ frame: "file:m03/f2.rs", node: "m03_f2_s5", item: null });
    expect(screen.getByRole("navigation", { name: "Map levels" })).toHaveTextContent(/synthetic.*m02 and m03.*m03.*f2\.rs/);
    await waitFor(() => expect(fake.shown).toHaveLength(1));
    expect(fake.shown[0]!.frame.nodes.get("sym:m03_f2_s5")!.highlighted).toBe(true);
  });

  it("restores a frame and a selected item with no node", async () => {
    at("#/map?item=area%3Aa01");
    mount();
    await waitFor(() => expect(selected()).toHaveTextContent("m02 and m03"));
    expect(level()).toMatch(/Areas/);
  });

  it("reaches siblings with the keyboard and opens and closes frames", async () => {
    at("#/map?in=mod%3Am03");
    const fake = mount();
    await waitFor(() => expect(options()).toHaveLength(8));
    const lb = listbox();
    await fireEvent.keyDown(lb, { key: "ArrowDown" });
    expect(selected()).toHaveTextContent("f0.rs");
    await fireEvent.keyDown(lb, { key: "ArrowRight" });
    expect(selected()).toHaveTextContent("f1.rs");
    expect(here().node).toBe("m03_f1");
    expect(lb.getAttribute("aria-activedescendant")).toBe(selected()!.id);
    await fireEvent.keyDown(lb, { key: "ArrowUp" });
    expect(selected()).toHaveTextContent("f0.rs");
    await fireEvent.keyDown(lb, { key: "ArrowLeft" });
    expect(selected()).toHaveTextContent("f7.rs");
    await fireEvent.keyDown(lb, { key: "Home" });
    expect(selected()).toHaveTextContent("f0.rs");
    await fireEvent.keyDown(lb, { key: "End" });
    expect(selected()).toHaveTextContent("f7.rs");

    await fireEvent.keyDown(lb, { key: "Enter" });
    await waitFor(() => expect(level()).toMatch(/Symbols/));
    expect(here()).toEqual({ frame: "file:m03/f7.rs", node: null, item: null });
    await waitFor(() => expect(fake.shown.at(-1)!.transition).toBe("in"));
    expect(fake.shown.at(-1)!.focus).toBe("file:m03/f7.rs");

    await fireEvent.keyDown(listbox(), { key: "Escape" });
    await waitFor(() => expect(level()).toMatch(/Files/));
    expect(selected()).toHaveTextContent("f7.rs");
    await waitFor(() => expect(fake.shown.at(-1)!.transition).toBe("out"));
  });

  it("opens from the renderer when zoomed in and closes when zoomed out", async () => {
    const fake = mount();
    await waitFor(() => expect(fake.shown).toHaveLength(1));
    fake.events().open("area:a00");
    await waitFor(() => expect(level()).toMatch(/Modules/));
    expect(options().map((o) => o.textContent)).toEqual([expect.stringContaining("m00"), expect.stringContaining("m01")]);
    fake.events().up();
    await waitFor(() => expect(level()).toMatch(/Areas/));
    expect(selected()).toHaveTextContent("m00 and m01");
    expect(here()).toEqual({ frame: null, node: null, item: "area:a00" });
  });

  it("follows the browser's back button", async () => {
    at("#/map?in=mod%3Am03");
    mount();
    await waitFor(() => expect(level()).toMatch(/Files/));
    at("#/map?in=file%3Am03%2Ff1.rs");
    window.dispatchEvent(new HashChangeEvent("hashchange"));
    await waitFor(() => expect(level()).toMatch(/Symbols/));
  });

  it("shows edge counts by relation on hover", async () => {
    at("#/map?in=file%3Am03%2Ff2.rs");
    const fake = mount();
    await waitFor(() => expect(fake.shown).toHaveLength(1));
    fake.events().hoverNode("sym:m03_f2_s5", { x: 10, y: 10 });
    const tip = await screen.findByRole("tooltip");
    expect(tip).toHaveTextContent("s5()");
    const rows = within(tip).getAllByRole("row").map((r) => r.textContent);
    expect(rows).toContain("calls11");
    fake.events().hoverNode(null, null);
    await waitFor(() => expect(screen.queryByRole("tooltip")).toBeNull());
  });

  it("draws inferred edges differently from extracted ones", async () => {
    at("#/map?in=mod%3Am03");
    const fake = mount();
    await waitFor(() => expect(fake.shown).toHaveLength(1));
    const edges = [...fake.shown[0]!.frame.edges.values()];
    const inferred = edges.find((e) => e.source === "file:m03/f0.rs" && e.target === "file:m03/f1.rs")!;
    expect(inferred.shape).toBe("curved");
    const top = fakeRenderer();
    at("#/map");
    mount(syntheticApi(synthetic()), top);
    await waitFor(() => expect(top.shown).toHaveLength(1));
    const shapes = new Set([...top.shown[0]!.frame.edges.values()].map((e) => `${e.shape}/${e.arrow}`));
    expect(shapes.size).toBeGreaterThan(1);
  });

  it("turns the edge confidence overlay on and shows its legend", async () => {
    at("#/map?in=mod%3Am03");
    const fake = mount();
    await waitFor(() => expect(fake.shown).toHaveLength(1));
    await fireEvent.click(screen.getByRole("checkbox", { name: "Edge confidence" }));
    await waitFor(() => expect(fake.restyled.length).toBeGreaterThan(0));
    const colors = new Set([...fake.restyled.at(-1)!.edges.values()].map((e) => e.color));
    expect(colors).toContain(CONFIDENCE_COLORS.INFERRED);
    expect(screen.getByLabelText("Edge confidence legend")).toHaveTextContent(/Extracted.*Inferred.*Ambiguous/);
  });

  it("clears the hover when the frame changes", async () => {
    const fake = mount();
    await waitFor(() => expect(fake.shown).toHaveLength(1));
    fake.events().hoverNode("area:a00", { x: 1, y: 1 });
    expect(await screen.findByRole("tooltip")).toBeInTheDocument();
    fake.events().open("area:a00");
    await waitFor(() => expect(level()).toMatch(/Modules/));
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("restyles instead of redrawing when a link lands in the frame on screen", async () => {
    at("#/map?in=mod%3Am03");
    const fake = mount();
    await waitFor(() => expect(fake.shown).toHaveLength(1));
    at("#/map?node=m03_f4");
    window.dispatchEvent(new HashChangeEvent("hashchange"));
    await waitFor(() => expect(selected()).toHaveTextContent("f4.rs"));
    expect(fake.shown).toHaveLength(1);
    expect(fake.restyled.at(-1)!.nodes.get("file:m03/f4.rs")!.highlighted).toBe(true);
  });

  it("prepares an active overlay for every frame it styles", async () => {
    const prepare = vi.fn();
    const probe = { id: "probe", label: "Probe", description: "", prepare };
    const fake = fakeRenderer();
    render(Route, { api: syntheticApi(synthetic()), renderer: fake.factory, overlays: [probe] });
    await waitFor(() => expect(fake.shown).toHaveLength(1));
    await fireEvent.click(screen.getByRole("checkbox", { name: "Probe" }));
    await waitFor(() => expect(prepare).toHaveBeenCalledTimes(1));
    fake.events().open("area:a01");
    await waitFor(() => expect(prepare).toHaveBeenCalledTimes(2));
    expect(prepare.mock.calls[1]![0].id).toBe("area:a01");
  });

  it("turns an overlay back off when it cannot prepare", async () => {
    const probe = { id: "probe", label: "Probe", description: "", prepare: async () => Promise.reject(new Error("no data")) };
    const fake = fakeRenderer();
    render(Route, { api: syntheticApi(synthetic()), renderer: fake.factory, overlays: [probe] });
    await waitFor(() => expect(fake.shown).toHaveLength(1));
    const box = screen.getByRole("checkbox", { name: "Probe" });
    await fireEvent.click(box);
    expect(await screen.findByRole("alert")).toHaveTextContent("Probe is off: no data");
    expect(box).not.toBeChecked();
  });

  it("turns off an overlay that fails on a new frame and still shows the frame", async () => {
    const probe = {
      id: "probe",
      label: "Probe",
      description: "",
      prepare: async (f: { id: string | null }) => (f.id === "area:a01" ? Promise.reject(new Error("no data")) : undefined),
    };
    const fake = fakeRenderer();
    render(Route, { api: syntheticApi(synthetic()), renderer: fake.factory, overlays: [probe] });
    await waitFor(() => expect(fake.shown).toHaveLength(1));
    await fireEvent.click(screen.getByRole("checkbox", { name: "Probe" }));
    fake.events().open("area:a01");
    await waitFor(() => expect(level()).toMatch(/Modules/));
    expect(screen.getByRole("alert")).toHaveTextContent("Probe is off: no data");
    expect(screen.getByRole("checkbox", { name: "Probe" })).not.toBeChecked();
  });

  it("records an opened frame in history only once it has loaded", async () => {
    const api = syntheticApi(synthetic());
    const real = api.hierarchy;
    api.hierarchy = async (id) => (id === "file:m00/f0.rs" ? Promise.reject(new Error("gone")) : real(id));
    const fake = mount(api);
    await waitFor(() => expect(fake.shown).toHaveLength(1));
    const before = history.length;
    fake.events().open("area:a00");
    await waitFor(() => expect(level()).toMatch(/Modules/));
    expect(history.length).toBe(before + 1);
    fake.events().open("mod:m00");
    await waitFor(() => expect(level()).toMatch(/Files/));
    expect(history.length).toBe(before + 2);
    fake.events().open("file:m00/f0.rs");
    expect(await screen.findByRole("alert")).toHaveTextContent("gone");
    expect(history.length).toBe(before + 2);
    expect(here().frame).toBe("mod:m00");
  });

  it("keeps the URL on the frame on screen when opening another fails", async () => {
    const api = syntheticApi(synthetic());
    const real = api.hierarchy;
    api.hierarchy = async (id) => (id === "mod:m01" ? Promise.reject(new Error("gone")) : real(id));
    at("#/map?in=mod%3Am00");
    const fake = mount(api);
    await waitFor(() => expect(fake.shown).toHaveLength(1));
    at("#/map?in=mod%3Am01");
    window.dispatchEvent(new HashChangeEvent("hashchange"));
    expect(await screen.findByRole("alert")).toHaveTextContent("gone");
    expect(here().frame).toBe("mod:m00");
  });

  it("says when the map cannot load", async () => {
    const api = syntheticApi(synthetic());
    api.repo = vi.fn(async () => Promise.reject(new Error("boom")));
    mount(api);
    expect(await screen.findByRole("alert")).toHaveTextContent("boom");
  });

  it("keeps the list working when the canvas cannot draw", async () => {
    const fake = fakeRenderer();
    fake.factory = () => {
      throw new Error("no WebGL");
    };
    mount(syntheticApi(synthetic()), fake);
    expect(await screen.findByText(/cannot draw here \(no WebGL\)/)).toBeInTheDocument();
    await waitFor(() => expect(options().length).toBe(9));
  });
});
