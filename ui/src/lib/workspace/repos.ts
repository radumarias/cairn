// Which repository of a system an item, an area or a file belongs to, read from
// `RepoSummary.repos`. Nothing here parses an id.
import type { Schemas } from "../../api/client";

export type RepoEntry = Schemas["RepoEntry"];

/** The repositories of a summary; empty for a single repository. */
type Repos = readonly RepoEntry[] | undefined;

/** Whether the summary is a system: it lists repositories. */
export function isSystem(repo: { repos?: Repos }): boolean {
  return (repo.repos?.length ?? 0) > 0;
}

/** The repository whose hierarchy item is `item` (`repo:<name>`). */
export function repoOfItem(repos: Repos, item: string): RepoEntry | null {
  return repos?.find((r) => r.item === item) ?? null;
}

/** The repository an area is listed under. */
export function repoOfArea(repos: Repos, area: string): RepoEntry | null {
  return repos?.find((r) => r.areas.includes(area)) ?? null;
}

/** The repository of a file, from its path `<name>/<path>`: the first segment. */
export function repoOfFile(repos: Repos, path: string): RepoEntry | null {
  const first = path.split("/", 1)[0];
  return repos?.find((r) => r.name === first) ?? null;
}

/** The repository of a repository item or an area; null for anything else or outside a system. */
export function repoOf(repos: Repos, id: string): RepoEntry | null {
  return repoOfItem(repos, id) ?? repoOfArea(repos, id);
}

/** The relation that says two things have the same shape: it has no direction. */
export const SAME_TYPE = "same_type_as";

/** What a repository's links to the others come to, as counts per other repository. */
export interface RepoLinks {
  dependsOn: { repo: string; count: number }[];
  usedBy: { repo: string; count: number }[];
  /** `same_type_as` has no direction: it is in neither list above. */
  sharesTypes: { repo: string; count: number }[];
}

/** The links of the root's hierarchy view, read from the side of repository item `item`. */
export function repoLinks(item: string, links: readonly Schemas["Link"][]): RepoLinks {
  const sum = (m: Map<string, number>) =>
    [...m].map(([repo, count]) => ({ repo, count })).sort((a, b) => b.count - a.count || a.repo.localeCompare(b.repo));
  const out = new Map<string, number>();
  const into = new Map<string, number>();
  const same = new Map<string, number>();
  const add = (m: Map<string, number>, k: string, n: number) => m.set(k, (m.get(k) ?? 0) + n);
  for (const l of links) {
    if (l.source === l.target || (l.source !== item && l.target !== item)) continue;
    const other = l.source === item ? l.target : l.source;
    if (l.relation === SAME_TYPE) add(same, other, l.count);
    else if (l.source === item) add(out, other, l.count);
    else add(into, other, l.count);
  }
  return { dependsOn: sum(out), usedBy: sum(into), sharesTypes: sum(same) };
}
