// Repository: in a system, colour every node by the repository it lies in, so
// where one repository ends and the next begins shows at a glance. Colours are
// the theme's tokens, read from the page (Sigma needs a concrete colour, not
// `var(--x)`); the fallbacks are the dark values.
import type { Frame } from "../model";
import { defineOverlay } from "../style";

const TOKENS: [name: string, fallback: string][] = [
  ["--syn-fn", "#7cc4f5"],
  ["--syn-string", "#e9c07f"],
  ["--syn-keyword", "#c3a6f7"],
  ["--syn-type", "#5fd8c6"],
  ["--syn-number", "#f4a2b0"],
  ["--syn-macro", "#e7a5f0"],
  ["--accent", "#3cc8b4"],
  ["--warn", "#f0b44c"],
];

/** The colour of the repository at `index` in the system; the tokens repeat past eight repositories. */
export function repositoryColor(index: number): string {
  const [name, fallback] = TOKENS[index % TOKENS.length]!;
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;
}

// The legend names the repositories of the frame last prepared.
let shown: { label: string; color: string }[] = [];

export default defineOverlay({
  id: "repository",
  label: "Repository",
  description: "Colours nodes by the repository of the system they lie in.",
  systemOnly: true,
  get legend() {
    return shown;
  },
  prepare(frame: Frame) {
    const seen = new Map<number, string>();
    for (const i of frame.items) if (i.repo) seen.set(i.repo.index, i.repo.name);
    shown = [...seen].sort((a, b) => a[0] - b[0]).map(([index, label]) => ({ label, color: repositoryColor(index) }));
  },
  node: (item) => (item.repo ? { color: repositoryColor(item.repo.index) } : {}),
});
