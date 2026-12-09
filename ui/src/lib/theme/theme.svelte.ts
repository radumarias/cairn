/**
 * The colour theme: a preference (dark, light or system) kept in localStorage,
 * and the theme it resolves to, written to `<html data-theme>`. Dark is the default.
 */
export type ThemePreference = "dark" | "light" | "system";
export type ResolvedTheme = "dark" | "light";

export const THEME_KEY = "cairn.theme";
export const THEME_PREFERENCES: readonly ThemePreference[] = ["dark", "light", "system"];

/** The parts of the browser the theme reads, so tests can pass fakes. */
export interface ThemeEnv {
  storage: Pick<Storage, "getItem" | "setItem"> | null;
  /** `matchMedia("(prefers-color-scheme: light)")`, or null where there is none. */
  prefersLight: Pick<MediaQueryList, "matches" | "addEventListener" | "removeEventListener"> | null;
  root: HTMLElement | null;
}

function browserEnv(): ThemeEnv {
  let storage: Storage | null = null;
  try {
    storage = window.localStorage;
  } catch {
    // Storage can be off (private mode, a policy): the theme still works for the session.
  }
  const prefersLight = typeof matchMedia === "function" ? matchMedia("(prefers-color-scheme: light)") : null;
  return { storage, prefersLight, root: document.documentElement };
}

export const theme = $state<{ preference: ThemePreference; resolved: ResolvedTheme }>({
  preference: "dark",
  resolved: "dark",
});

let env: ThemeEnv | null = null;
let stopListening: (() => void) | null = null;

/** Read a stored preference; anything unknown is the default, dark. */
export function parsePreference(v: string | null | undefined): ThemePreference {
  return v === "light" || v === "system" || v === "dark" ? v : "dark";
}

export function resolve(pref: ThemePreference, systemLight: boolean): ResolvedTheme {
  if (pref === "system") return systemLight ? "light" : "dark";
  return pref;
}

function apply() {
  if (!env) return;
  theme.resolved = resolve(theme.preference, env.prefersLight?.matches ?? false);
  env.root?.setAttribute("data-theme", theme.resolved);
}

/** Load the stored preference and apply it. Call once before mounting the app. */
export function initTheme(e: ThemeEnv = browserEnv()): void {
  stopListening?.();
  env = e;
  let stored: string | null = null;
  try {
    stored = e.storage?.getItem(THEME_KEY) ?? null;
  } catch {
    stored = null;
  }
  theme.preference = parsePreference(stored);
  const onChange = () => apply();
  e.prefersLight?.addEventListener("change", onChange);
  stopListening = () => e.prefersLight?.removeEventListener("change", onChange);
  apply();
}

/** Choose a theme; the choice is kept for the next visit. */
export function setTheme(pref: ThemePreference): void {
  theme.preference = pref;
  try {
    env?.storage?.setItem(THEME_KEY, pref);
  } catch {
    // Not persisted; still applied.
  }
  apply();
}
