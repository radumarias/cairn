import { get, post, type Schemas } from "../../api/client";

export type PathList = Schemas["PathList"];
export type PathView = Schemas["PathView"];
export type Path = Schemas["Path"];
export type Step = Schemas["Step"];
export type Checkpoint = Schemas["Checkpoint"];
export type CheckpointResult = Schemas["CheckpointResult"];
export type Progress = Schemas["Progress"];
export type ProgressState = Schemas["ProgressState"];
export type Edge = Schemas["Edge"];
export type Node = Schemas["Node"];
export type SourceSlice = Schemas["SourceSlice"];

/** What the player reads and writes. Tests pass a fake. */
export interface PathsApi {
  paths(): Promise<PathList>;
  path(id: string): Promise<PathView>;
  progress(): Promise<Progress[]>;
  markRead(step: string): Promise<Progress>;
  answer(step: string, answer: string[]): Promise<CheckpointResult>;
  source(file: string, start: number, end: number): Promise<SourceSlice>;
  node(id: string): Promise<Node>;
}

export const httpPathsApi: PathsApi = {
  paths: () => get("/api/paths"),
  path: (id) => get("/api/path", { id }),
  progress: async () => (await get("/api/progress")).progress,
  markRead: (step) => post("/api/progress", { step }),
  answer: (step, answer) => post("/api/checkpoint", { step, answer }),
  source: (file, start, end) => get("/api/source", { file, start, end }),
  node: async (id) => (await get("/api/node", { id })).node,
};
