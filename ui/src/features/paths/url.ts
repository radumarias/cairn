// The path player's place in the URL fragment.
//
//   #/paths                         the list of paths
//   #/paths?id=<path id>            the player, at the step the learner left (or the first)
//   #/paths?id=<path id>&step=<n>   the player at step n (0-based)

export interface PathsLocation {
  /** The open path; null shows the list. */
  id: string | null;
  /** The 0-based step asked for; null lets the player resume. */
  step: number | null;
}

/** A link that opens the player on a path, at a step when one is given. */
export function pathHref(id: string, step?: number): string {
  const p = new URLSearchParams({ id });
  if (step !== undefined) p.set("step", String(Math.max(0, Math.trunc(step))));
  return `#/paths?${p}`;
}

/** Read the location from a fragment such as `#/paths?id=follow-request&step=2`. */
export function parsePathsHash(hash: string): PathsLocation {
  const q = hash.indexOf("?");
  const params = new URLSearchParams(q < 0 ? "" : hash.slice(q + 1));
  const raw = params.get("step");
  const n = raw !== null && /^\d+$/.test(raw) ? Number(raw) : null;
  return { id: params.get("id") || null, step: n };
}
