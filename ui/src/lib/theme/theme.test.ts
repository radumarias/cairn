import { describe, expect, it } from "vitest";
import tokens from "./tokens.css?raw";
import { THEME_KEY, initTheme, parsePreference, resolve, setTheme, theme, type ThemeEnv } from "./theme.svelte";

function env(stored: string | null, systemLight = false) {
  const store = new Map<string, string>(stored === null ? [] : [[THEME_KEY, stored]]);
  const listeners: (() => void)[] = [];
  const media = {
    matches: systemLight,
    addEventListener: (_: string, l: () => void) => listeners.push(l),
    removeEventListener: () => {},
  };
  const root = document.createElement("html");
  const e: ThemeEnv = {
    storage: { getItem: (k) => store.get(k) ?? null, setItem: (k, v) => void store.set(k, v) },
    prefersLight: media as unknown as ThemeEnv["prefersLight"],
    root,
  };
  return { e, store, root, media, fire: () => listeners.forEach((l) => l()) };
}

describe("theme", () => {
  it("is dark by default, even when the system prefers light", () => {
    const { e, root } = env(null, true);
    initTheme(e);
    expect(theme.preference).toBe("dark");
    expect(root.getAttribute("data-theme")).toBe("dark");
  });

  it("keeps the choice and applies it", () => {
    const { e, store, root } = env(null);
    initTheme(e);
    setTheme("light");
    expect(store.get(THEME_KEY)).toBe("light");
    expect(root.getAttribute("data-theme")).toBe("light");
    // The next visit starts with it.
    const next = env("light");
    initTheme(next.e);
    expect(theme.resolved).toBe("light");
    expect(next.root.getAttribute("data-theme")).toBe("light");
  });

  it("follows the system when asked, and its changes", () => {
    const { e, root, media, fire } = env("system", false);
    initTheme(e);
    expect(theme.resolved).toBe("dark");
    media.matches = true;
    fire();
    expect(theme.resolved).toBe("light");
    expect(root.getAttribute("data-theme")).toBe("light");
  });

  it("reads unknown or missing values as dark", () => {
    expect(parsePreference("purple")).toBe("dark");
    expect(parsePreference(null)).toBe("dark");
    expect(resolve("system", true)).toBe("light");
    expect(resolve("light", false)).toBe("light");
  });

  it("works when storage throws", () => {
    const { e, root } = env(null);
    e.storage = {
      getItem: () => {
        throw new Error("denied");
      },
      setItem: () => {
        throw new Error("denied");
      },
    };
    initTheme(e);
    setTheme("light");
    expect(root.getAttribute("data-theme")).toBe("light");
  });
});

// WCAG AA: 4.5:1 for normal text.
function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const f = (c: number) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  return 0.2126 * f(r!) + 0.7152 * f(g!) + 0.0722 * f(b!);
}
function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi! + 0.05) / (lo! + 0.05);
}
function block(selector: string): Record<string, string> {
  const start = tokens.indexOf(selector + " {");
  const body = tokens.slice(start, tokens.indexOf("}", start));
  return Object.fromEntries([...body.matchAll(/--([\w-]+):\s*(#[0-9a-f]{6});/gi)].map((m) => [m[1]!, m[2]!]));
}

describe("tokens", () => {
  for (const [name, selector] of [["dark", ':root[data-theme="dark"]'], ["light", ':root[data-theme="light"]']] as const) {
    it(`${name}: text colours meet WCAG AA on every surface`, () => {
      const t = block(selector);
      const text = ["text", "muted", "faint", "accent", "warn", "danger", ...Object.keys(t).filter((k) => k.startsWith("syn-"))];
      for (const fg of text) {
        for (const bg of ["bg", "surface", "surface-2"]) {
          expect(contrast(t[fg]!, t[bg]!), `${fg} on ${bg}`).toBeGreaterThanOrEqual(4.5);
        }
      }
      expect(contrast(t["accent-text"]!, t["accent"]!)).toBeGreaterThanOrEqual(4.5);
    });
  }

  it("the light theme sets every colour the dark one does", () => {
    const dark = Object.keys(block(':root[data-theme="dark"]'));
    const light = Object.keys(block(':root[data-theme="light"]'));
    expect(light.sort()).toEqual(dark.sort());
  });
});
