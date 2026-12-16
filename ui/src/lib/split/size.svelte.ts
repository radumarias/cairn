/**
 * The width of a panel the reader can resize, in CSS pixels, kept in
 * localStorage so it is the same on the next visit.
 */
export class PanelSize {
  /** The width now, always between `min` and `max`. */
  value = $state(0);

  constructor(
    /** The localStorage key, `cairn.size.<name>`. */
    readonly key: string,
    readonly initial: number,
    readonly min: number,
    readonly max: number,
  ) {
    this.value = this.clamp(Number(read(key) ?? initial));
  }

  clamp(v: number): number {
    return Number.isFinite(v) ? Math.round(Math.min(this.max, Math.max(this.min, v))) : this.initial;
  }

  /** Sets the width; `keep` false leaves it unsaved (mid-drag) until `save`. */
  set(v: number, keep = true) {
    this.value = this.clamp(v);
    if (keep) this.save();
  }

  save() {
    write(this.key, String(this.value));
  }

  reset() {
    this.value = this.initial;
    write(this.key, null);
  }
}

/** Storage can be off (private mode, a policy): sizes then last for the session. */
function storage(): Storage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}
function read(key: string): string | null {
  return storage()?.getItem(key) ?? null;
}
function write(key: string, v: string | null) {
  try {
    if (v === null) storage()?.removeItem(key);
    else storage()?.setItem(key, v);
  } catch {
    // Full or refused: the size still holds for the session.
  }
}

/** One per panel, so a panel keeps its width when its view opens again. */
export const sizes = {
  side: new PanelSize("cairn.size.side", 432, 280, 900),
  flows: new PanelSize("cairn.size.flows", 336, 240, 720),
  mapItems: new PanelSize("cairn.size.map-items", 288, 200, 640),
  pathTool: new PanelSize("cairn.size.path-tool", 360, 280, 720),
  playerOutline: new PanelSize("cairn.size.player-outline", 256, 160, 480),
  playerFacts: new PanelSize("cairn.size.player-facts", 256, 160, 480),
};
