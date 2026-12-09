import { post, type Schemas } from "../../api/client";

export type GraphExport = Schemas["GraphExport"];
export type GraphFilter = Schemas["GraphFilter"];

/** `exportGraph`: the graph, or the part of it the filter keeps. */
export function exportGraph(filter: GraphFilter, init?: RequestInit): Promise<GraphExport> {
  return post("/api/export", filter, init);
}
