// The overlay framework. Every file in `overlays/` that default-exports an
// overlay (see `defineOverlay`) is picked up here; there is no list to edit.
import type { Overlay } from "./style";

export function collectOverlays(modules: Record<string, { default?: Overlay }>): Overlay[] {
  const seen = new Set<string>();
  const out: Overlay[] = [];
  for (const path of Object.keys(modules).sort()) {
    const o = modules[path]?.default;
    if (!o || typeof o.id !== "string" || seen.has(o.id)) {
      console.warn(`map overlay ${path} ignored: no default export with a unique id`);
      continue;
    }
    seen.add(o.id);
    out.push(o);
  }
  return out;
}

export const overlays: Overlay[] = collectOverlays(
  import.meta.glob<{ default?: Overlay }>(["./overlays/*.ts", "!./overlays/*.test.ts"], { eager: true }),
);
