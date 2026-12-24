/** Whether a key press is meant for the page: not for a field, not with a modifier, and no dialog is open. */
export function isPlainKey(e: KeyboardEvent): boolean {
  if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey) return false;
  if (e.target instanceof HTMLElement && (e.target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName))) return false;
  return !document.querySelector("dialog[open], [role=dialog][aria-modal=true]");
}

/** Whether the reader asked for less movement. */
export const calm = (): boolean => typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
