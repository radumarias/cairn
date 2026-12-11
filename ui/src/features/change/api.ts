import { get, type Schemas } from "../../api/client";

export type ChangePrep = Schemas["ChangePrep"];
export type Node = Schemas["Node"];

/** The reads the screen makes. Tests pass a fake. */
export interface ChangeApi {
  search(q: string): Promise<Node[]>;
  prep(id: string): Promise<ChangePrep>;
}

export const httpChangeApi: ChangeApi = {
  search: async (q) => (await get("/api/search", { q, limit: 8 })).nodes,
  prep: (id) => get("/api/change", { id }),
};
