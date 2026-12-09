// The map's place in the URL fragment. Other views link into the map with `mapHref`.
//
//   #/map                                   the areas, nothing selected
//   #/map?in=<frame>                        a frame is open (an area id or a hierarchy id)
//   #/map?in=<frame>&node=<NodeId>          an item that stands for a graph node is selected
//   #/map?in=<frame>&item=<id>              an item with no graph node is selected
//   #/map?node=<NodeId>                     the map finds the frame that holds the node

export interface MapLocation {
  /** The open frame; null is the top level. */
  frame: string | null;
  /** The selected graph node. */
  node: string | null;
  /** The selected area or hierarchy item, when it has no graph node. */
  item: string | null;
}

export const EMPTY: MapLocation = { frame: null, node: null, item: null };

/** Read the map's location from a fragment such as `#/map?in=mod:src&node=x`. */
export function parseMapHash(hash: string): MapLocation {
  const q = hash.indexOf("?");
  const params = new URLSearchParams(q < 0 ? "" : hash.slice(q + 1));
  const read = (k: string) => params.get(k) || null;
  return { frame: read("in"), node: read("node"), item: read("node") ? null : read("item") };
}

/** The fragment for a map location. */
export function mapHash(loc: MapLocation): string {
  const params = new URLSearchParams();
  if (loc.frame) params.set("in", loc.frame);
  if (loc.node) params.set("node", loc.node);
  else if (loc.item) params.set("item", loc.item);
  const q = params.toString();
  return q ? `#/map?${q}` : "#/map";
}

/** A link that opens the map on one graph node, selected, at the level that holds it. */
export function mapHref(nodeId: string): string {
  return mapHash({ frame: null, node: nodeId, item: null });
}

export function sameLocation(a: MapLocation, b: MapLocation): boolean {
  return a.frame === b.frame && a.node === b.node && a.item === b.item;
}
