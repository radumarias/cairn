// The workspace's place in the URL fragment. One route renders the shell; the
// fragment picks the canvas view and the selection:
//
//   #/start, #/map, #/trace, ...         the canvas view with that id
//   #/map?...&node=<NodeId>              the map at a node, which is also selected
//   #/map, #/map?in=..&item=..           the map with no node selected: nothing is selected
//   #/trace?from=<NodeId>&to=<NodeId>    the trace view; the view reads the ends itself
//   #/node?id=<NodeId>                   select a node; the canvas keeps its view
//   #/node/<NodeId>                      the same, as a path
//   #/node                               clear the selection
import type { WorkspaceLocation } from "./model";

/** Read what a fragment says about the workspace. The view id is not checked here. */
export function parseLocation(hash: string): WorkspaceLocation {
  const raw = hash.replace(/^#/, "");
  const q = raw.indexOf("?");
  const path = q < 0 ? raw : raw.slice(0, q);
  const params = new URLSearchParams(q < 0 ? "" : raw.slice(q + 1));
  const parts = path.split("/").filter(Boolean);
  const head = parts[0];
  if (head === undefined) return {};
  if (head === "node") {
    if (parts.length > 1) return { node: safeDecode(parts.slice(1).join("/")) || null };
    return { node: params.get("id") || null };
  }
  const loc: WorkspaceLocation = { view: head };
  // The map keeps its selection in the fragment: the workspace follows it.
  if (head === "map") loc.node = params.get("node") || null;
  return loc;
}

function safeDecode(s: string): string {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
}

/** The fragment that selects a node. Matches the node links the features already write. */
export function nodeHash(id: string): string {
  return `#/node?id=${encodeURIComponent(id)}`;
}

/** The fragment that clears the selection and keeps the view. */
export const NO_SELECTION = "#/node";

/** The fragment for a canvas view with nothing else in it. */
export function viewHash(view: string): string {
  return `#/${view}`;
}
