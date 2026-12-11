import { get, post, type Schemas } from "../../api/client";

export type PathList = Schemas["PathList"];
export type PathView = Schemas["PathView"];
export type Path = Schemas["Path"];
export type Step = Schemas["Step"];
export type Checkpoint = Schemas["Checkpoint"];
export type CheckpointResult = Schemas["CheckpointResult"];
export type ProgressReport = Schemas["ProgressReport"];
export type Progress = Schemas["Progress"];
export type ProgressState = Schemas["ProgressState"];
export type Edge = Schemas["Edge"];
export type Node = Schemas["Node"];
export type Narration = Schemas["Narration"];

/** The reads and writes the tour makes. Tests pass a fake. */
export interface TourApi {
  paths(): Promise<PathList>;
  path(id: string): Promise<PathView>;
  progress(): Promise<ProgressReport>;
  markRead(step: string): Promise<Progress>;
  answer(step: string, answer: string[]): Promise<CheckpointResult>;
  /** The `calls` edges that leave a node, for the hop labels. */
  callsFrom(id: string): Promise<{ nodes: Node[]; edges: Edge[] }>;
  /** The narrated text of a step; null when there is none (no agent, or the server has no route yet). */
  narration(slot: Step["slot"]): Promise<{ narration: Narration | null; stale: boolean }>;
}

export const httpTourApi: TourApi = {
  paths: () => get("/api/paths"),
  path: (id) => get("/api/path", { id }),
  progress: () => get("/api/progress"),
  markRead: (step) => post("/api/progress", { step }),
  answer: (step, answer) => post("/api/checkpoint", { step, answer }),
  callsFrom: (id) => get("/api/neighbours", { id, direction: "out", relation: "calls" }),
  narration: async (slot) => {
    try {
      const v = await get("/api/narration", { kind: slot.kind, id: slot.id });
      return { narration: v.narration, stale: v.stale };
    } catch {
      return { narration: null, stale: false, agent_ready: false };
    }
  },
};
