import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import Overlay from "./Overlay.svelte";
import { SHORTCUTS, commandFor } from "./shortcuts";

function press(key: string, init: KeyboardEventInit = {}, target: EventTarget = document.body) {
  const e = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init });
  Object.defineProperty(e, "target", { value: target });
  return e;
}

describe("commandFor", () => {
  it("maps /, ? and Escape to their commands", () => {
    expect(commandFor(press("/"))).toBe("search");
    expect(commandFor(press("?", { shiftKey: true }))).toBe("help");
    expect(commandFor(press("Escape"))).toBe("up");
    expect(commandFor(press("a"))).toBeNull();
  });

  it("ignores keys typed into a field, with a modifier, in a dialog or already handled", () => {
    const input = document.createElement("input");
    expect(commandFor(press("/", {}, input))).toBeNull();
    const box = document.createElement("input");
    box.type = "checkbox";
    expect(commandFor(press("/", {}, box))).toBe("search");
    expect(commandFor(press("/", {}, document.createElement("textarea")))).toBeNull();
    expect(commandFor(press("/", { ctrlKey: true }))).toBeNull();
    const dialog = document.createElement("div");
    dialog.setAttribute("role", "dialog");
    const inside = document.createElement("button");
    dialog.append(inside);
    expect(commandFor(press("Escape", {}, inside))).toBeNull();
    const handled = press("Escape");
    handled.preventDefault();
    expect(commandFor(handled)).toBeNull();
  });

  it("every global command is listed in the help", () => {
    const listed = SHORTCUTS.flatMap((g) => g.items).map((s) => s.command).filter(Boolean);
    expect(new Set(listed)).toEqual(new Set(["search", "help", "up"]));
  });
});

describe("Overlay", () => {
  it("lists the shortcuts and closes on Escape", async () => {
    const { rerender } = render(Overlay, { open: true });
    const dialog = screen.getByRole("dialog", { name: "Keyboard shortcuts" });
    expect(dialog).toHaveTextContent("Search symbols and files");
    expect(dialog).toHaveTextContent("Go up one breadcrumb level");
    await fireEvent.keyDown(dialog, { key: "Escape" });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await rerender({ open: true });
    await fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});
