// Loads one level of the canvas from the API: the cards of a scope and, for
// the containers among them, the cards they hold.
import { WorkspaceData, areaTrail, buildTrail, isSystem, repoOfArea, repoOfItem, rootTrail, type Category, type Crumb, type Granularity } from "../../lib/workspace";
import {
  MAX_CARDS,
  areaCard,
  repoCard,
  itemCard,
  isHidden,
  keepMostConnected,
  type Area,
  type Card,
  type HierarchyItem,
  type HierarchyView,
  type LevelSource,
  type Link,
  type RepoEntry,
  type RepoSummary,
  type SourceItem,
} from "./model";

/** The reads the canvas needs. `WorkspaceData` answers them and caches per graph. */
export interface CanvasApi {
  repo(): Promise<RepoSummary>;
  /** A hierarchy item and its children; no id is the repository root. */
  hierarchy(id?: string): Promise<HierarchyView>;
}

export interface LevelOptions {
  granularity?: Granularity;
  /** Cards per screen; containers are only loaded for the items that can be shown. */
  budget?: number;
  /** Keys the reader unfolded. */
  expanded?: ReadonlySet<string>;
  /** Categories filtered out: they take no place on screen, so they do not count against the budget. */
  hidden?: readonly Category[];
}

/** At most this many requests at once, per canvas. */
const CONCURRENCY = 6;

/** Runs at most `max` calls at once; the rest wait their turn, in order. */
export class Limiter {
  #active = 0;
  readonly #queue: (() => void)[] = [];
  constructor(private readonly max: number) {}

  async run<T>(f: () => Promise<T>): Promise<T> {
    if (this.#active < this.max) this.#active++;
    else await new Promise<void>((r) => this.#queue.push(r));
    try {
      return await f();
    } finally {
      // Hand the slot straight to the next caller, so none can slip in between.
      const next = this.#queue.shift();
      if (next) next();
      else this.#active--;
    }
  }
}

export class CanvasData {
  /** One limit for all the reads of the canvas, however they nest. */
  readonly #limit = new Limiter(CONCURRENCY);

  constructor(private readonly api: CanvasApi = new WorkspaceData()) {}

  private hierarchy(id?: string): Promise<HierarchyView> {
    return this.#limit.run(() => this.api.hierarchy(id));
  }

  repo(): Promise<RepoSummary> {
    return this.api.repo();
  }

  /** A view, or null when it cannot be read: the item is then drawn as a plain card. */
  private async view(id: string): Promise<HierarchyView | null> {
    try {
      return await this.hierarchy(id);
    } catch {
      return null;
    }
  }

  /**
   * The breadcrumb down to an area or hierarchy item, for a fragment that names
   * a level (`#/explore?in=`); null when the graph has no such item.
   */
  async trailTo(id: string): Promise<Crumb[] | null> {
    const repo = await this.api.repo();
    if (id === repo.root) return rootTrail(repo);
    const area = repo.areas.find((a) => a.id === id);
    if (area) return areaTrail(repo, area);
    // Up the parents to the root; a hierarchy is shallow, the bound only guards a cycle.
    const ancestors: HierarchyItem[] = [];
    for (let at: string | null = id; at !== null && ancestors.length < 64; ) {
      const v = await this.view(at);
      if (!v) return null;
      ancestors.unshift(v.item);
      at = v.item.parent;
    }
    const trail = buildTrail(repo, ancestors);
    return trail.at(-1)?.id === id ? trail : null;
  }

  /** The level a breadcrumb step opens; null or the repository step is the top: the areas. */
  async level(scope: Crumb | null, opts: LevelOptions = {}): Promise<LevelSource> {
    const repo = await this.api.repo();
    if (isSystem(repo)) {
      if (!scope || scope.level === "system") return this.system(repo);
      if (scope.level === "repo") {
        const entry = repoOfItem(repo.repos, scope.id);
        if (!entry) throw new Error(`There is no repository ${scope.label} in this system any more.`);
        // No areas (a tiny repository): its hierarchy instead.
        if (!entry.areas.length) return this.items(await this.hierarchy(entry.item), entry.name, opts);
        return this.areas(repo, entry);
      }
    } else if (!scope || scope.level === "repo") {
      if (repo.areas.length) return this.areas(repo);
      // No areas (a tiny repository): the top of the hierarchy instead.
      return this.items(await this.hierarchy(), repo.name, opts);
    }
    if (scope.level === "area") {
      const area = repo.areas.find((a) => a.id === scope.id);
      if (!area) throw new Error(`There is no area ${scope.label} in this graph any more.`);
      return this.area(area, opts);
    }
    return this.items(await this.hierarchy(scope.id), scope.label, opts);
  }

  /** Each member's view, and the links between members found in their parents' views. */
  private async members(area: Area): Promise<{ views: HierarchyView[]; links: Link[] }> {
    const views = (await Promise.all(area.members.map((m) => this.view(m)))).filter((v): v is HierarchyView => v !== null);
    const ids = new Set(views.map((v) => v.item.id));
    const parents = [...new Set(views.map((v) => v.item.parent).filter((p): p is string => p !== null))];
    const parentViews = await Promise.all(parents.map((p) => this.view(p)));
    const links = parentViews.flatMap((v) => v?.links ?? []).filter((l) => ids.has(l.source) && ids.has(l.target));
    return { views, links };
  }

  /** The top of a system: one container per repository holding its areas, and the links between repositories. */
  private async system(repo: RepoSummary): Promise<LevelSource> {
    const [top, ...levels] = await Promise.all([this.hierarchy(), ...repo.repos.map((r) => this.areas(repo, r))]);
    const items: SourceItem[] = repo.repos.map((entry, i) => {
      const sub = levels[i]!;
      const item = top.children.find((c) => c.id === entry.item);
      const card = repoCard(item ?? { id: entry.item, level: "repo", label: entry.name, parent: top.item.id, children: [], node: null, counts: [] }, entry.readme, entry.areas.length);
      return { card, inner: sub.items.length >= 2 ? { cards: sub.items.map((it) => it.card), links: sub.links } : null };
    });
    const crosses = (l: Link) => {
      const a = repoOfItem(repo.repos, l.source);
      const b = repoOfItem(repo.repos, l.target);
      return a !== null && b !== null && a !== b;
    };
    return { key: repo.root, title: repo.name, noun: "repositories", items, links: top.links, system: true, crosses };
  }

  /**
   * The top level: one card per area; an area of several parts holds them as cards.
   * For a repository of a system, only its own areas.
   */
  private async areas(repo: RepoSummary, entry?: RepoEntry): Promise<LevelSource> {
    const areas = entry ? repo.areas.filter((a) => repoOfArea(repo.repos, a.id) === entry) : repo.areas;
    const ids = new Set(areas.map((a) => a.id));
    const all = await Promise.all(areas.map((a) => this.members(a)));
    const items: SourceItem[] = areas.map((area, i) => {
      const { views, links } = all[i]!;
      return {
        card: areaCard(area, views.map((v) => v.item)),
        inner: views.length >= 2 ? { cards: views.map(ownCard), links } : null,
      };
    });
    const links = entry ? repo.area_links.filter((l) => ids.has(l.source) && ids.has(l.target)) : repo.area_links;
    return { key: entry?.item ?? repo.root, title: entry?.name ?? repo.name, noun: "areas", items, links };
  }

  /** An area opened: its members, each holding its children. */
  private async area(area: Area, opts: LevelOptions): Promise<LevelSource> {
    const { views, links } = await this.members(area);
    const cards = views.map(ownCard);
    const shown = this.shown(area.id, cards, links, opts);
    const items: SourceItem[] = views.map((v, i) => ({
      card: cards[i]!,
      inner: shown.has(v.item.id) && holds(v.item, opts) ? innerOf(v) : null,
    }));
    return { key: area.id, title: area.name, noun: "parts", items, links };
  }

  /** A hierarchy item opened: its children; those with children of their own hold them. */
  private async items(view: HierarchyView, title: string, opts: LevelOptions): Promise<LevelSource> {
    const nodes = new Map(view.nodes.map((n) => [n.id, n]));
    const cards = view.children.map((c) => itemCard(c, c.node ? nodes.get(c.node) : null));
    const shown = this.shown(view.item.id, cards, view.links, opts);
    const open = view.children.filter((c) => shown.has(c.id) && holds(c, opts));
    const views = new Map<string, HierarchyView | null>();
    await Promise.all(open.map(async (c) => views.set(c.id, await this.view(c.id))));
    const items: SourceItem[] = view.children.map((c, i) => {
      const v = views.get(c.id);
      return { card: cards[i]!, inner: v ? innerOf(v) : null };
    });
    const noun = view.item.level === "file" || view.item.level === "symbol" ? "symbols" : "items";
    return { key: view.item.id, title, noun, items, links: view.links };
  }

  /** The children that can be on screen (as `foldLevel` will choose them), so containers are loaded only for those. */
  private shown(key: string, cards: readonly Card[], links: readonly Link[], opts: LevelOptions): Set<string> {
    const budget = opts.budget ?? MAX_CARDS;
    const hidden = opts.hidden ?? [];
    const ids = cards.filter((c) => !isHidden(c, hidden)).map((c) => c.id);
    if (opts.expanded?.has(key) || ids.length <= budget) return new Set(ids);
    return new Set(keepMostConnected(ids, links, budget - 1));
  }
}

/** Whether an item is drawn as a container of its children. Files hold their symbols only at symbol granularity. */
function holds(item: HierarchyItem, opts: LevelOptions): boolean {
  if (item.children.length < 2) return false;
  return item.level !== "file" || opts.granularity === "symbols";
}

function ownCard(v: HierarchyView): ReturnType<typeof itemCard> {
  const node = v.item.node ? v.nodes.find((n) => n.id === v.item.node) : null;
  return itemCard(v.item, node);
}

function innerOf(v: HierarchyView): SourceItem["inner"] {
  if (v.children.length < 2) return null;
  const nodes = new Map(v.nodes.map((n) => [n.id, n]));
  return { cards: v.children.map((c) => itemCard(c, c.node ? nodes.get(c.node) : null)), links: v.links };
}
