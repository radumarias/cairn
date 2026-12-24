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
      { keys: ["/"], description: "Search lessons, files and symbols", command: "search" },
      { keys: [`${mod}+K`], description: "Open or close search" },
      { keys: ["?"], description: "Show this list", command: "help" },
      { keys: ["Esc"], description: "Go up one breadcrumb level, or close a dialog", command: "up" },
    ],
  },
  {
    title: "Learn",
    items: [
      { keys: ["Right", "n"], description: "Next stop" },
      { keys: ["Left", "p"], description: "Back" },
      { keys: ["d", "m", "c"], description: "Diagram, map or code" },
      { keys: ["1-9"], description: "Choose an answer" },
      { keys: ["Enter"], description: "Check the answer" },
    ],
  },
  {
    title: "Explore",
    items: [
      { keys: ["f"], description: "Open or close the filter" },
      { keys: ["s"], description: "Show or hide the symbols in the files" },
      { keys: ["+", "-", "0"], description: "Closer, further away, or the whole map" },
      { keys: ["Arrows"], description: "Move the map" },
      { keys: ["Left", "Right"], description: "Walk along a path" },
      { keys: ["Esc"], description: "Take back the last step: code, path or selection" },
    ],
  },
  {
    title: "Flows",
    items: [{ keys: ["Right", "Left"], description: "Next step, or the one before" }],
  },
  {
    title: "Overview graph",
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
  {
    title: "Path player",
    items: [
      { keys: ["n", "j", "Right"], description: "Next step" },
      { keys: ["p", "k", "Left"], description: "Previous step" },
      { keys: ["1-9"], description: "Choose a checkpoint answer" },
      { keys: ["Enter"], description: "Check the answer" },
      { keys: ["r"], description: "Try again after a wrong answer" },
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

/** Keys typed into a field, pressed with a modifier, inside a dialog, or already handled. */
function ignored(e: KeyboardEvent): boolean {
  if (e.defaultPrevented || e.isComposing || e.ctrlKey || e.metaKey || e.altKey) return true;
  if (typing(e.target)) return true;
  return e.target instanceof Element && !!e.target.closest("dialog, [role='dialog'], [role='alertdialog']");
}

/**
 * Whether a view's own single-key shortcuts (the path player's `n`, `p`, `1`-`9`)
 * must leave this key press alone: whenever `commandFor` would (a field, a
 * modifier, a dialog, a modal dialog open wherever focus is), and also on a
 * slider or colour picker, which take arrows and digits themselves.
 */
export function viewKeyBlocked(e: KeyboardEvent): boolean {
  if (ignored(e) || modalOpen()) return true;
  return e.target instanceof HTMLInputElement && (e.target.type === "range" || e.target.type === "color");
}

/** A modal dialog (the search palette, this list, the welcome) is on screen. */
function modalOpen(): boolean {
  return typeof document !== "undefined" && document.querySelector("dialog[open], [aria-modal='true']") !== null;
}

/**
 * The global command a key press asks for, or null. Keys typed into a field,
 * pressed with a modifier, inside a dialog or while a modal dialog is open
 * (it handles its own keys), or already handled by a view (`defaultPrevented`)
 * run nothing.
 */
export function commandFor(e: KeyboardEvent): Command | null {
  if (ignored(e) || modalOpen()) return null;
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
