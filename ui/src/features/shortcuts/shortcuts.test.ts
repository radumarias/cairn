import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import Overlay from "./Overlay.svelte";
import { SHORTCUTS, commandFor, viewKeyBlocked } from "./shortcuts";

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

describe("viewKeyBlocked", () => {
  it("is off for a plain key, and on in a field, with a modifier or while a modal dialog is open", () => {
    expect(viewKeyBlocked(press("n"))).toBe(false);
    expect(viewKeyBlocked(press("n", {}, document.createElement("input")))).toBe(true);
    expect(viewKeyBlocked(press("n", { altKey: true }))).toBe(true);
    const slider = document.createElement("input");
    slider.type = "range";
    expect(viewKeyBlocked(press("ArrowRight", {}, slider))).toBe(true);
    const box = document.createElement("input");
    box.type = "checkbox";
    expect(viewKeyBlocked(press("n", {}, box))).toBe(false);
    const modal = document.createElement("div");
    modal.setAttribute("role", "dialog");
    modal.setAttribute("aria-modal", "true");
    document.body.append(modal);
    try {
      // Focus is on the page, not in the dialog: still off, and the global keys too.
      expect(viewKeyBlocked(press("n"))).toBe(true);
      expect(commandFor(press("Escape"))).toBeNull();
      expect(commandFor(press("?", { shiftKey: true }))).toBeNull();
    } finally {
      modal.remove();
    }
  });
});

describe("Overlay", () => {
  it("lists the path player's keys", () => {
    render(Overlay, { open: true });
    const dialog = screen.getByRole("dialog", { name: "Keyboard shortcuts" });
    expect(dialog).toHaveTextContent("Path player");
    for (const text of ["Next step", "Previous step", "Choose a checkpoint answer", "Check the answer", "Try again after a wrong answer"]) {
      expect(dialog).toHaveTextContent(text);
    }
  });


  it("lists the shortcuts and closes on Escape", async () => {
    const { rerender } = render(Overlay, { open: true });
    const dialog = screen.getByRole("dialog", { name: "Keyboard shortcuts" });
    expect(dialog).toHaveTextContent("Search lessons, files and symbols");
    expect(dialog).toHaveTextContent("Go up one breadcrumb level");
    await fireEvent.keyDown(dialog, { key: "Escape" });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await rerender({ open: true });
    await fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});
