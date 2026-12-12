// Loads frames from the API and remembers where every item sits, so going up a
// level, the breadcrumb and deep links need no extra requests once an item is known.
import { get, type Schemas } from "../../api/client";
import { isSystem, repoOfItem, type RepoEntry } from "../../lib/workspace/repos";
import { NO_AREA_COLOR, PALETTE } from "./style";
import {
  areaFrame,
  areasFrame,
  foldAreas,
  OTHER_AREAS,
  systemFrame,
  type FoldedAreas,
  hierarchyFrame,
  rootFrame,
  type Area,
  type Frame,
  type HierarchyItem,
  type HierarchyView,
  type Link,
  type RepoSummary,
} from "./model";

export type NodeDetail = Schemas["NodeDetail"];

/** The three operations the map reads. */
export interface MapApi {
  repo(): Promise<RepoSummary>;
  hierarchy(id: string): Promise<HierarchyView>;
  node(id: string): Promise<NodeDetail>;
}

export const httpApi: MapApi = {
  repo: () => get("/api/repo"),
  hierarchy: (id) => get("/api/hierarchy", { id }),
  node: (id) => get("/api/node", { id }),
};

export interface Crumb {
  id: string | null;
  label: string;
}

/** Where a deep link to a node lands: the frame to open and the item to select. */
export interface Located {
  frame: string | null;
  key: string;
}

// Guards the walks up the tree against a cycle in a malformed hierarchy.
const MAX_DEPTH = 64;
/** At most this many requests at once when a frame needs several. */
const CONCURRENCY = 6;

/** `Promise.all(items.map(f))`, with at most `CONCURRENCY` calls running. */
export async function inBatches<T, R>(items: readonly T[], f: (item: T) => Promise<R>): Promise<R[]> {
  const out: R[] = new Array(items.length);
  let next = 0;
  const worker = async () => {
    while (next < items.length) {
      const i = next++;
      out[i] = await f(items[i]!);
    }
  };
  await Promise.all(Array.from({ length: Math.min(CONCURRENCY, items.length) }, worker));
  return out;
}

export class MapData {
  private repoP: Promise<RepoSummary> | null = null;
  private areas = new Map<string, Area>();
  /** Area member id to the id of the area node drawn for it. */
  private memberArea = new Map<string, string>();
  private items = new Map<string, HierarchyItem>();
  private views = new Map<string, Promise<HierarchyView>>();
  private colors = new Map<string, string>();
  /** In a system: each repository's folded areas, by repository item. */
  private folds = new Map<string, FoldedAreas>();
  /** In a system: the repository of every area drawn, the folded node included. */
  private areaRepo = new Map<string, string>();
  private entries: readonly RepoEntry[] = [];

  constructor(private readonly api: MapApi = httpApi) {}

  repo(): Promise<RepoSummary> {
    this.repoP ??= this.api.repo().then((repo) => {
      // In a system each repository folds its own areas: areas of different repositories never share a node.
      const groups = isSystem(repo)
        ? repo.repos!.map((r) => {
            const mine = new Set(r.areas);
            const part = { areas: repo.areas.filter((a) => mine.has(a.id)), area_links: repo.area_links.filter((l) => mine.has(l.source) && mine.has(l.target)) };
            const folded = foldAreas(part, `${OTHER_AREAS}:${r.name}`);
            this.folds.set(r.item, folded);
            for (const a of [...part.areas, ...folded.areas]) this.areaRepo.set(a.id, r.name);
            return { areas: part.areas, folded };
          })
        : [{ areas: repo.areas, folded: foldAreas(repo) }];
      this.entries = repo.repos ?? [];
      let next = 0;
      for (const { areas, folded } of groups) {
        for (const a of [...areas, ...folded.areas]) this.areas.set(a.id, a);
        folded.areas.forEach((a) => this.colors.set(a.id, PALETTE[next++ % PALETTE.length]!));
        for (const a of areas) {
          const shown = folded.shownAs.get(a.id) ?? a.id;
          for (const m of a.members) this.memberArea.set(m, shown);
          this.colors.set(a.id, this.colors.get(shown) ?? NO_AREA_COLOR);
        }
      }
      this.entries.forEach((r, i) => this.colors.set(r.item, PALETTE[i % PALETTE.length]!));
      return repo;
    });
    this.repoP.catch(() => (this.repoP = null));
    return this.repoP;
  }

  private view(id: string): Promise<HierarchyView> {
    let p = this.views.get(id);
    if (!p) {
      p = this.api.hierarchy(id).then((v) => {
        if (v.item.id !== id) throw new Error(`The server answered for ${v.item.id}, not ${id}.`);
        this.items.set(v.item.id, v.item);
        for (const c of v.children) this.items.set(c.id, c);
        return v;
      });
      p.catch(() => this.views.delete(id));
      this.views.set(id, p);
    }
    return p;
  }

  private async item(id: string): Promise<HierarchyItem> {
    return this.items.get(id) ?? (await this.view(id)).item;
  }

  /** Whether `id` names an area (or the folded "more areas" node). */
  async isArea(id: string): Promise<boolean> {
    await this.repo();
    return this.areas.has(id);
  }

  /** The frame above `id`: the area for an area member, null (the top) for an area or the root. */
  async parentOf(id: string): Promise<string | null> {
    const repo = await this.repo();
    if (id === repo.root || repoOfItem(this.entries, id)) return null;
    if (this.areas.has(id)) return this.areaRepoItem(id);
    const area = this.memberArea.get(id);
    if (area) return area;
    const parent = (await this.item(id)).parent;
    // The hierarchy root is drawn as the areas, never as a frame of its own.
    return parent === repo.root ? null : parent;
  }

  /** The repository item above an area in a system; null (the top) for a single repository. */
  private areaRepoItem(area: string): string | null {
    const name = this.areaRepo.get(area);
    return this.entries.find((r) => r.name === name)?.item ?? null;
  }

  /** The area `id` lies in, if any. */
  async areaOf(id: string | null): Promise<string | null> {
    await this.repo();
    let cur = id;
    for (let i = 0; cur !== null && i < MAX_DEPTH; i++) {
      if (this.areas.has(cur)) return cur;
      const area = this.memberArea.get(cur);
      if (area) return area;
      cur = await this.parentOf(cur);
    }
    return null;
  }

  /** The colour of an area, in display order; call after `repo()` has resolved. */
  colorOf(area: string | null): string {
    return (area && this.colors.get(area)) || NO_AREA_COLOR;
  }

  /** The graph node an item stands for; null for an area or an item with no node. */
  async nodeOf(id: string): Promise<string | null> {
    if (await this.isArea(id)) return null;
    return (await this.item(id)).node;
  }

  async label(id: string): Promise<string> {
    await this.repo();
    return this.areas.get(id)?.name ?? repoOfItem(this.entries, id)?.name ?? (await this.item(id)).label;
  }

  /** The frames from the top down to `id`, for the breadcrumb. */
  async trail(id: string | null): Promise<Crumb[]> {
    const repo = await this.repo();
    const crumbs: Crumb[] = [];
    let cur = id;
    for (let i = 0; cur !== null && i < MAX_DEPTH; i++) {
      crumbs.unshift({ id: cur, label: await this.label(cur) });
      cur = await this.parentOf(cur);
    }
    return [{ id: null, label: repo.name }, ...crumbs];
  }

  /** Load one frame. `null` is the top level. */
  async frame(id: string | null): Promise<Frame> {
    const repo = await this.repo();
    if (id === null) return this.tag(isSystem(repo) ? systemFrame(repo.name, this.entries, await this.view(repo.root)) : rootFrame(repo));
    const folded = this.folds.get(id);
    if (folded) return this.tag(areasFrame(repoOfItem(this.entries, id)!.name, folded, id));
    const area = this.areas.get(id);
    if (area) return this.tag(await this.openArea(area));
    const [view, inside] = await Promise.all([this.view(id), this.areaOf(id)]);
    return this.tag(hierarchyFrame(view, (child) => inside ?? this.memberArea.get(child) ?? null));
  }

  /** In a system, record each item's repository, for the repository overlay; a single repository is left as it is. */
  private tag(f: Frame): Frame {
    if (this.entries.length === 0) return f;
    const items = f.items.map((it) => {
      const name = repoOfItem(this.entries, it.key)?.name ?? (it.area ? this.areaRepo.get(it.area) : undefined);
      const index = this.entries.findIndex((r) => r.name === name);
      return index < 0 ? it : { ...it, repo: { name: name!, index } };
    });
    return { ...f, items };
  }

  private async openArea(area: Area): Promise<Frame> {
    // The API names members by id only, so the first opening reads each
    // member's view; a few at a time, and cached for when it is opened.
    const members = await inBatches(area.members, (m) => this.item(m));
    // Links between members live in their parents' views. Members under
    // different parents have no rolled-up link between them in the API.
    const parents = [...new Set(members.map((m) => m.parent).filter((p): p is string => p !== null))];
    const views = await inBatches(parents, (p) => this.view(p));
    const links: Link[] = views.flatMap((v) => v.links);
    return areaFrame(area, members, links);
  }

  /** Find the frame that holds a graph node, from its ancestors. */
  async locate(nodeId: string): Promise<Located> {
    await this.repo();
    const detail = await this.api.node(nodeId);
    for (const a of detail.ancestors) this.items.set(a.id, a);
    const last = detail.ancestors.at(-1);
    if (!last) throw new Error(`${detail.node.label} is not on the map: it has no place in the hierarchy.`);
    return { frame: await this.parentOf(last.id), key: last.id };
  }
}
