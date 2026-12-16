import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it } from "vitest";
import { PanelSize } from "./size.svelte";
import Splitter from "./Splitter.svelte";

beforeEach(() => localStorage.clear());

describe("PanelSize", () => {
  it("keeps the width between its bounds and across visits", () => {
    const a = new PanelSize("cairn.size.t", 300, 200, 500);
    expect(a.value).toBe(300);
    a.set(900);
    expect(a.value).toBe(500);
    a.set(250.4);
    expect(new PanelSize("cairn.size.t", 300, 200, 500).value).toBe(250);
    a.reset();
    expect(localStorage.getItem("cairn.size.t")).toBeNull();
    localStorage.setItem("cairn.size.t", "nonsense");
    expect(new PanelSize("cairn.size.t", 300, 200, 500).value).toBe(300);
  });
});

describe("Splitter", () => {
  it("widens a panel on its right as the pointer drags left, and with the keys", async () => {
    const size = new PanelSize("cairn.size.s", 300, 200, 500);
    render(Splitter, { size, label: "Resize the side panel" });
    const handle = screen.getByRole("separator", { name: "Resize the side panel" });
    expect(handle).toHaveAttribute("aria-valuenow", "300");
    await fireEvent.pointerDown(handle, { button: 0, clientX: 600, pointerId: 1 });
    await fireEvent.pointerMove(handle, { clientX: 540, pointerId: 1 });
    expect(size.value).toBe(360);
    expect(document.body).toHaveClass("resizing");
    expect(localStorage.getItem("cairn.size.s")).toBeNull();
    await fireEvent.pointerUp(handle, { pointerId: 1 });
    expect(localStorage.getItem("cairn.size.s")).toBe("360");
    expect(document.body).not.toHaveClass("resizing");
    await fireEvent.pointerMove(handle, { clientX: 100, pointerId: 1 });
    expect(size.value).toBe(360);
    await fireEvent.keyDown(handle, { key: "ArrowLeft" });
    expect(handle).toHaveAttribute("aria-valuenow", "376");
    await fireEvent.keyDown(handle, { key: "End" });
    expect(size.value).toBe(500);
    await fireEvent.dblClick(handle);
    expect(size.value).toBe(300);
  });

  it("starts from the width on screen when CSS holds the panel under its stored width", async () => {
    localStorage.setItem("cairn.size.c", "450");
    const size = new PanelSize("cairn.size.c", 300, 200, 500);
    render(Splitter, { size, label: "Resize the side panel" });
    const handle = screen.getByRole("separator");
    const panel = document.createElement("aside");
    panel.getBoundingClientRect = () => ({ width: 320 }) as DOMRect;
    handle.after(panel);
    await fireEvent.pointerDown(handle, { button: 0, clientX: 600, pointerId: 1 });
    await fireEvent.pointerMove(handle, { clientX: 610, pointerId: 1 });
    expect(size.value).toBe(310);
    await fireEvent.pointerUp(handle, { pointerId: 1 });
    size.set(450);
    await fireEvent.keyDown(handle, { key: "ArrowRight" });
    expect(size.value).toBe(304);
  });

  it("widens a panel on its left as the pointer drags right", async () => {
    const size = new PanelSize("cairn.size.l", 300, 200, 500);
    render(Splitter, { size, label: "Resize the steps list", grows: "right" });
    const handle = screen.getByRole("separator");
    await fireEvent.pointerDown(handle, { button: 0, clientX: 300, pointerId: 1 });
    await fireEvent.pointerMove(handle, { clientX: 340, pointerId: 1 });
    expect(size.value).toBe(340);
    await fireEvent.pointerUp(handle, { pointerId: 1 });
    await fireEvent.keyDown(handle, { key: "ArrowLeft", shiftKey: true });
    expect(size.value).toBe(276);
  });
});
