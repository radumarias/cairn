// The three modes and what each one sets. Pure: the switch, the shell and the
// tests all read this table, and the help in the toolbar is written from it.
import { PANEL_TABS, type Granularity, type PanelTab, type Persona, type Workspace } from "../../lib/workspace";

/** How much an edge says on the canvas. */
export type EdgeDetail = "hover" | "labels" | "full";
/** How much a card shows. */
export type CardDensity = "roomy" | "normal" | "compact";

export interface Mode {
  id: Persona;
  label: string;
  /** One line under the label in the help. */
  blurb: string;
  granularity: Granularity;
  /** The side-panel tab that opens, and the one listed first. */
  tab: PanelTab;
  /** `hover`: edge labels only on hover; `labels`: a label when there are few edges; `full`: every edge, with its confidence. */
  edges: EdgeDetail;
  /** `roomy`: summaries, no paths or signatures; `normal`; `compact`: more cards, less prose. */
  density: CardDensity;
}

export const MODES: readonly Mode[] = [
  {
    id: "overview",
    label: "Overview",
    blurb: "Areas and their summaries, no code.",
    granularity: "files",
    tab: "info",
    edges: "hover",
    density: "roomy",
  },
  {
    id: "learn",
    label: "Learn",
    blurb: "The tour, checkpoints and progress first.",
    granularity: "files",
    tab: "tour",
    edges: "labels",
    density: "normal",
  },
  {
    id: "deep",
    label: "Deep dive",
    blurb: "Symbols, source and every edge with its confidence.",
    granularity: "symbols",
    tab: "info",
    edges: "full",
    density: "compact",
  },
];

export const DEFAULT_PERSONA: Persona = "learn";

export function modeOf(id: Persona): Mode {
  return MODES.find((m) => m.id === id)!;
}

export function isPersona(v: unknown): v is Persona {
  return MODES.some((m) => m.id === v);
}

/** The side-panel tabs in the order a mode lists them: its own tab first. */
export function tabOrder(id: Persona): PanelTab[] {
  const first = modeOf(id).tab;
  return [first, ...PANEL_TABS.filter((t) => t !== first)];
}

/** Switch mode and set that mode's defaults. The same mode again changes nothing. */
export function applyPersona(ws: Workspace, id: Persona): void {
  if (id === ws.persona) return;
  forcePersona(ws, id);
}

/** As `applyPersona`, also when the mode is already current (the first load). */
export function forcePersona(ws: Workspace, id: Persona): void {
  const m = modeOf(id);
  ws.setPersona(id);
  ws.setGranularity(m.granularity);
  ws.setTab(m.tab);
}

/** The mode a fragment asks for: `#/explore?persona=deep`. Anything else says nothing. */
export function personaFromHash(hash: string): Persona | null {
  const q = hash.indexOf("?");
  if (q < 0) return null;
  const v = new URLSearchParams(hash.slice(q + 1)).get("persona");
  return isPersona(v) ? v : null;
}

const KEY = "cairn.persona.";

/** The mode last chosen for a repository on this machine. */
export function loadPersona(repo: string, storage: Pick<Storage, "getItem"> | null = safeStorage()): Persona | null {
  try {
    const v = storage?.getItem(KEY + repo);
    return isPersona(v) ? v : null;
  } catch {
    return null;
  }
}

export function savePersona(repo: string, id: Persona, storage: Pick<Storage, "setItem"> | null = safeStorage()): void {
  try {
    storage?.setItem(KEY + repo, id);
  } catch {
    // Not kept: the mode falls back to the default next time, which is harmless.
  }
}

function safeStorage(): Storage | null {
  try {
    return localStorage;
  } catch {
    return null;
  }
}
