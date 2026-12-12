// The views the canvas can show. The first entry is the default: the card
// canvas. The Sigma map stays reachable as "Overview graph".
import CardCanvas from "../features/canvas/Route.svelte";
import DomainView from "../features/domain/Route.svelte";
import { VIEW_ID as EXPLORE, crumbHash } from "../features/canvas/url";
import { mapHash, mapHref } from "../features/map/url";
import { views as registry } from "../lib/registry";
import { routes } from "../lib/routes";
import type { CanvasView, Crumb } from "../lib/workspace";

/** Views shown as toolbar tabs; the rest go in the "More" menu. */
const PRIMARY = new Set(["explore", "start", "paths", "map", "trace"]);

/**
 * The crumb that shows everything: the system, or the single repository's root.
 * A system's repository crumb has the id of its repository item, never the root's.
 */
const SINGLE_ROOT = "repo";
const isWholeGraph = (c: Crumb) => c.level === "system" || (c.level === "repo" && c.id === SINGLE_ROOT);

const extra: Record<string, Partial<CanvasView>> = {
  map: {
    label: "Overview graph",
    // On the map a breadcrumb step selects that item in its frame.
    crumbHref: (c) =>
      c.node
        ? mapHref(c.node)
        : isWholeGraph(c)
          ? mapHash({ frame: null, node: null, item: null })
          : c.level === "repo"
            ? // A repository of a system frames that repository.
              mapHash({ frame: c.id, node: null, item: null })
            : mapHash({ frame: null, node: null, item: c.id }),
    href: (selection) => (selection ? mapHref(selection) : "#/map"),
  },
};

export const canvasViews: CanvasView[] = [
  // The canvas keeps a level without a node (an area, a directory) in the fragment.
  { id: EXPLORE, label: "Explore", component: CardCanvas, primary: true, crumbHref: crumbHash },
  ...routes.map((r) => ({
    id: r.id,
    label: r.label,
    component: registry[r.id]!,
    primary: PRIMARY.has(r.id),
    ...extra[r.id],
  })),
  { id: "domain", label: "Domains", component: DomainView, primary: false, wholeRepo: true },
];

export const DEFAULT_VIEW = canvasViews[0]!.id;

export function viewById(id: string): CanvasView | undefined {
  return canvasViews.find((v) => v.id === id);
}
