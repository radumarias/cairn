/** The workspace's global keyboard shortcuts: one table for the help overlay and the key handler. */
export type Command = "search" | "help" | "up";

export interface Shortcut {
  /** Keys as shown, one entry per alternative. */
  keys: string[];
  description: string;
  /** The global command it runs; shortcuts handled inside a view have none. */
  command?: Command;
}

export interface ShortcutGroup {
  title: string;
  items: Shortcut[];
}

const mac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform ?? "");
const mod = mac ? "Cmd" : "Ctrl";

export const SHORTCUTS: ShortcutGroup[] = [
  {
    title: "Anywhere",
    items: [
      { keys: ["/"], description: "Search symbols and files", command: "search" },
      { keys: [`${mod}+K`], description: "Open or close search" },
      { keys: ["?"], description: "Show this list", command: "help" },
      { keys: ["Esc"], description: "Go up one breadcrumb level, or close a dialog", command: "up" },
    ],
  },
  {
    title: "Map",
    items: [
      { keys: ["Arrows"], description: "Move between items" },
      { keys: ["Enter", "+"], description: "Open the selected item" },
      { keys: ["Esc", "-"], description: "Go up a level" },
    ],
  },
  {
    title: "Search",
    items: [
      { keys: ["Up", "Down"], description: "Move through the results" },
      { keys: ["Enter"], description: "Open the highlighted result" },
    ],
  },
];

function typing(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  const tag = target.tagName;
  if (tag === "TEXTAREA" || tag === "SELECT") return true;
  if (tag !== "INPUT") return false;
  const type = (target as HTMLInputElement).type;
  return !["checkbox", "radio", "button", "submit", "reset", "range", "color"].includes(type);
}

/**
 * The global command a key press asks for, or null. Keys typed into a field,
 * pressed with a modifier, inside a dialog, or already handled by a view
 * (`defaultPrevented`) run nothing.
 */
export function commandFor(e: KeyboardEvent): Command | null {
  if (e.defaultPrevented || e.isComposing || e.ctrlKey || e.metaKey || e.altKey) return null;
  if (typing(e.target)) return null;
  if (e.target instanceof Element && e.target.closest("[role='dialog'], [role='alertdialog']")) return null;
  switch (e.key) {
    case "/":
      return "search";
    case "?":
      return "help";
    case "Escape":
      return "up";
    default:
      return null;
  }
}
