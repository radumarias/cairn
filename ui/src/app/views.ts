// The views the canvas can show. The card canvas (UX2) adds itself here and
// becomes the first entry; the Sigma map stays reachable.
import { mapHash, mapHref } from "../features/map/url";
import { views as registry } from "../lib/registry";
import { routes } from "../lib/routes";
import type { CanvasView } from "../lib/workspace";

/** Views shown as toolbar tabs; the rest go in the "More" menu. */
const PRIMARY = new Set(["start", "map", "trace"]);

const extra: Record<string, Partial<CanvasView>> = {
  map: {
    // On the map a breadcrumb step selects that item in its frame.
    crumbHref: (c) =>
      c.node
        ? mapHref(c.node)
        : c.level === "repo"
          ? mapHash({ frame: null, node: null, item: null })
          : mapHash({ frame: null, node: null, item: c.id }),
    href: (selection) => (selection ? mapHref(selection) : "#/map"),
  },
};

export const canvasViews: CanvasView[] = routes.map((r) => ({
  id: r.id,
  label: r.label,
  component: registry[r.id]!,
  primary: PRIMARY.has(r.id),
  ...extra[r.id],
}));

export const DEFAULT_VIEW = canvasViews[0]!.id;

export function viewById(id: string): CanvasView | undefined {
  return canvasViews.find((v) => v.id === id);
}
