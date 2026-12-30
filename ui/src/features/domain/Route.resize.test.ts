import { fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import { expect, it, vi } from "vitest";
import ready from "../../../../fixtures/api/getDomains.json?raw";
import Route from "./Route.svelte";

// In a file of its own: Svelte makes one observer for the whole page, the first time a size is bound.
const sized: (() => void)[] = [];
vi.stubGlobal("ResizeObserver", class {
  constructor(private cb: ResizeObserverCallback) {}
  observe(target: Element) {
    sized.push(() => this.cb([{ target } as ResizeObserverEntry], this as unknown as ResizeObserver));
  }
  unobserve() {}
  disconnect() {}
});
vi.stubGlobal("fetch", vi.fn(async () => new Response(ready, { status: 200 })));

it("leaves the map where the reader scrolled it while a panel is resized by a few pixels", async () => {
  let width = 800;
  const w = vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(() => width);
  const h = vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
  const scroll = vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(() => {});
  const resize = async (to: number) => {
    width = to;
    sized.forEach((f) => f());
    await tick();
  };
  try {
    render(Route);
    await fireEvent.click(await screen.findByRole("button", { name: /Answer a read/ }));
    await resize(800);
    await tick();
    scroll.mockClear();
    await resize(804);
    await resize(808);
    expect(scroll).not.toHaveBeenCalled();
    await resize(400);
    expect(scroll).toHaveBeenCalled();
  } finally {
    for (const s of [w, h, scroll]) s.mockRestore();
  }
});
