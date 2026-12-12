import type { Schemas } from "../../api/client";
import type { Crumb } from "./model";
import { repoOfArea } from "./repos";

type HierarchyItem = Schemas["HierarchyItem"];
type Area = Schemas["Area"];
type RepoSummary = Schemas["RepoSummary"];

/** What the breadcrumb needs from the repository summary. */
export interface TrailRepo {
  name: string;
  areas: Pick<Area, "id" | "name" | "members">[];
}

/**
 * The breadcrumb for a node: repository, area, then its hierarchy ancestors
 * (packages, modules, file, enclosing symbols) down to the node itself.
 * `ancestors` is `NodeDetail.ancestors`: root first, the node's own item last.
 * In a system the root is the system and the repository follows it, so the
 * trail reads system, repository, area, and on down.
 */
export function buildTrail(repo: TrailRepo, ancestors: readonly HierarchyItem[]): Crumb[] {
  const out: Crumb[] = [];
  const [root, ...below] = ancestors;
  if (!root) return out;
  const system = root.level === "system";
  out.push({ id: root.id, level: system ? "system" : "repo", label: repo.name, node: root.node });
  let rest = below;
  // The repository the package rule compares against: the system's name never names a package.
  let name = repo.name;
  if (system && below[0]) {
    out.push({ id: below[0].id, level: "repo", label: below[0].label, node: below[0].node });
    name = below[0].label;
    rest = below.slice(1);
  }
  const ids = new Set(ancestors.map((a) => a.id));
  const area = repo.areas.find((a) => a.members.some((m) => ids.has(m)));
  if (area) out.push({ id: area.id, level: "area", label: area.name, node: null });
  rest.forEach((a, i) => {
    // A single-package repository names its package after itself: the step adds nothing,
    // unless it is the node asked for.
    if (a.level === "package" && a.label === name && i < rest.length - 1) return;
    // The levels above the package have no crumb of their own below the root.
    const level = a.level === "repo" || a.level === "system" ? "package" : a.level;
    out.push({ id: a.id, level, label: a.label, node: a.node });
  });
  return out;
}

/** The breadcrumb of the root alone: the repository, or the system when it has repositories. */
export function rootTrail(repo: { name: string; root: string; repos?: readonly unknown[] }): Crumb[] {
  const level = repo.repos?.length ? "system" : "repo";
  return [{ id: repo.root, level, label: repo.name, node: null }];
}

/** The breadcrumb of an area: the root, the area's repository in a system, then the area. */
export function areaTrail(repo: RepoSummary, area: Pick<Area, "id" | "name">): Crumb[] {
  const entry = repoOfArea(repo.repos, area.id);
  return [
    ...rootTrail(repo),
    ...(entry ? [{ id: entry.item, level: "repo" as const, label: entry.name, node: null }] : []),
    { id: area.id, level: "area", label: area.name, node: null },
  ];
}
