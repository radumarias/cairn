// The canvas keeps a level with no graph node (an area, a directory) in the
// fragment, so Back, Forward and reload come back to it:
//
//   #/explore?in=<HierarchyItem or Area id>
//
// A level with a node is a selection and uses the workspace's own `#/node?id=`.
import { nodeHash, type Crumb } from "../../lib/workspace";

export const VIEW_ID = "explore";

/** Where a breadcrumb step leads on the canvas. */
export function crumbHash(crumb: Pick<Crumb, "id" | "node">): string {
  return crumb.node ? nodeHash(crumb.node) : `#/${VIEW_ID}?in=${encodeURIComponent(crumb.id)}`;
}

/** The level a fragment names (`in=`), or null when it names none or is not the canvas's. */
export function levelIn(hash: string): string | null {
  const raw = hash.replace(/^#/, "");
  const q = raw.indexOf("?");
  const path = q < 0 ? raw : raw.slice(0, q);
  if (path.split("/").filter(Boolean)[0] !== VIEW_ID || q < 0) return null;
  return new URLSearchParams(raw.slice(q + 1)).get("in") || null;
}
