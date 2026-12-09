// Loads frames from the API and remembers where every item sits, so going up a
// level, the breadcrumb and deep links need no extra requests once an item is known.
import { get, type Schemas } from "../../api/client";
import { NO_AREA_COLOR, PALETTE } from "./style";
import {
  areaFrame,
  foldAreas,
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

  constructor(private readonly api: MapApi = httpApi) {}

  repo(): Promise<RepoSummary> {
    this.repoP ??= this.api.repo().then((repo) => {
      const folded = foldAreas(repo);
      for (const a of [...repo.areas, ...folded.areas]) this.areas.set(a.id, a);
      folded.areas.forEach((a, i) => this.colors.set(a.id, PALETTE[i % PALETTE.length]!));
      for (const a of repo.areas) {
        const shown = folded.shownAs.get(a.id) ?? a.id;
        for (const m of a.members) this.memberArea.set(m, shown);
        this.colors.set(a.id, this.colors.get(shown) ?? NO_AREA_COLOR);
      }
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
    if (this.areas.has(id) || id === repo.root) return null;
    const area = this.memberArea.get(id);
    if (area) return area;
    const parent = (await this.item(id)).parent;
    // The hierarchy root is drawn as the areas, never as a frame of its own.
    return parent === repo.root ? null : parent;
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
    return this.areas.get(id)?.name ?? (await this.item(id)).label;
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
    if (id === null) return rootFrame(repo);
    const area = this.areas.get(id);
    if (area) return this.openArea(area);
    const [view, inside] = await Promise.all([this.view(id), this.areaOf(id)]);
    return hierarchyFrame(view, (child) => inside ?? this.memberArea.get(child) ?? null);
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
