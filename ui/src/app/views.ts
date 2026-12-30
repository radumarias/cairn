// The views of the workspace. The first entry is the default. Learn, Explore and
// Flows have tabs; the older views are in the "More" menu, where the card canvas
// is called "Cards" and the Sigma map "Overview graph".
import CardCanvas from "../features/canvas/Route.svelte";
import DomainView from "../features/domain/Route.svelte";
import { VIEW_ID as CARDS, crumbHash } from "../features/canvas/url";
import { mapHash, mapHref } from "../features/map/url";
import { ATLAS, FLOWS, LEARN, homeHref, stopHref } from "../lib/atlas/address";
import { loader } from "../lib/atlas/load.svelte";
import { progress } from "../lib/atlas/progress.svelte";
import { views as registry } from "../lib/registry";
import { routes } from "../lib/routes";
import type { CanvasView, Crumb } from "../lib/workspace";

/** Learn opens where the reader left off, and from a stop it leads to the start page. */
function learnHref(open: boolean): string {
  const last = progress.last;
  return !open && last && loader.codebase?.stops.has(last) ? stopHref(last) : homeHref;
}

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
  { id: LEARN, label: "Learn", component: registry[LEARN]!, primary: true, wide: true, href: (_, open) => learnHref(open) },
  { id: ATLAS, label: "Explore", component: registry[ATLAS]!, primary: true, wide: true },
  { id: FLOWS, label: "Flows", component: registry[FLOWS]!, primary: true, wide: true },
  // The canvas keeps a level without a node (an area, a directory) in the fragment.
  { id: CARDS, label: "Cards", component: CardCanvas, primary: false, crumbHref: crumbHash },
  ...routes.map((r) => ({
    id: r.id,
    label: r.label,
    component: registry[r.id]!,
    primary: false,
    ...extra[r.id],
  })),
  { id: "domain", label: "Domains", component: DomainView, primary: false, wholeRepo: true },
];

export const DEFAULT_VIEW = canvasViews[0]!.id;
/** Where a link to a node opens when the view on screen shows none. */
export const NODE_VIEW = CARDS;

export function viewById(id: string): CanvasView | undefined {
  return canvasViews.find((v) => v.id === id);
}
