import type { Schemas } from "../../api/client";
import type { Crumb } from "./model";

type HierarchyItem = Schemas["HierarchyItem"];
type Area = Schemas["Area"];

/** What the breadcrumb needs from the repository summary. */
export interface TrailRepo {
  name: string;
  areas: Pick<Area, "id" | "name" | "members">[];
}

/**
 * The breadcrumb for a node: repository, area, then its hierarchy ancestors
 * (packages, modules, file, enclosing symbols) down to the node itself.
 * `ancestors` is `NodeDetail.ancestors`: root first, the node's own item last.
 */
export function buildTrail(repo: TrailRepo, ancestors: readonly HierarchyItem[]): Crumb[] {
  const out: Crumb[] = [];
  const [root, ...rest] = ancestors;
  if (!root) return out;
  out.push({ id: root.id, level: "repo", label: repo.name, node: root.node });
  const ids = new Set(ancestors.map((a) => a.id));
  const area = repo.areas.find((a) => a.members.some((m) => ids.has(m)));
  if (area) out.push({ id: area.id, level: "area", label: area.name, node: null });
  rest.forEach((a, i) => {
    // A single-package repository names its package after itself: the step adds nothing,
    // unless it is the node asked for.
    if (a.level === "package" && a.label === repo.name && i < rest.length - 1) return;
    // A level above the package has no crumb of its own below the root. In a system (level `system`
    // at the root, `repo` below it) the repository reads as a package until the breadcrumb learns the level.
    const level = a.level === "repo" || a.level === "system" ? "package" : a.level;
    out.push({ id: a.id, level, label: a.label, node: a.node });
  });
  return out;
}

/** The breadcrumb of the repository root alone. */
export function rootTrail(repo: { name: string; root: string }): Crumb[] {
  return [{ id: repo.root, level: "repo", label: repo.name, node: null }];
}
