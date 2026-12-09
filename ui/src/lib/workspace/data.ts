import { get, type Schemas } from "../../api/client";

type RepoSummary = Schemas["RepoSummary"];
type HierarchyView = Schemas["HierarchyView"];
type NodeDetail = Schemas["NodeDetail"];

/** The reads the shell needs. Tests pass a fake. */
export interface WorkspaceApi {
  repo(): Promise<RepoSummary>;
  /** A hierarchy item and its children; no id is the repository root. */
  hierarchy(id?: string): Promise<HierarchyView>;
  node(id: string): Promise<NodeDetail>;
}

export const httpWorkspaceApi: WorkspaceApi = {
  repo: () => get("/api/repo"),
  hierarchy: (id) => get("/api/hierarchy", id ? { id } : {}),
  node: (id) => get("/api/node", { id }),
};

/**
 * Remembers answers for the life of one graph: the shell makes a new one when
 * the graph changes. A failed request is forgotten so the next call retries.
 */
export class WorkspaceData {
  private repoP: Promise<RepoSummary> | null = null;
  private views = new Map<string, Promise<HierarchyView>>();
  private nodes = new Map<string, Promise<NodeDetail>>();

  constructor(private readonly api: WorkspaceApi = httpWorkspaceApi) {}

  repo(): Promise<RepoSummary> {
    if (!this.repoP) {
      const p = this.api.repo();
      this.repoP = p;
      p.catch(() => {
        if (this.repoP === p) this.repoP = null;
      });
    }
    return this.repoP;
  }

  hierarchy(id?: string): Promise<HierarchyView> {
    return cached(this.views, id ?? "", () => this.api.hierarchy(id));
  }

  node(id: string): Promise<NodeDetail> {
    return cached(this.nodes, id, () => this.api.node(id));
  }
}

function cached<T>(map: Map<string, Promise<T>>, key: string, load: () => Promise<T>): Promise<T> {
  let p = map.get(key);
  if (!p) {
    p = load();
    map.set(key, p);
    const mine = p;
    p.catch(() => {
      if (map.get(key) === mine) map.delete(key);
    });
  }
  return p;
}
