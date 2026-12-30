import type { Schemas } from "../../../api/client";

type Node = Schemas["Node"];

/** The answer to `POST api/search/semantic`: what the agent says, its order, and how many it chose. */
export interface SemanticResults {
  reply: Schemas["Reply"] | null;
  nodes: Node[];
  ranked: number;
}

export class SemanticError extends Error {}

/**
 * Candidates are Cairn's own matches and their graph neighbours; the local agent
 * only reorders them. This route is not in `openapi.yaml` yet, so the types are
 * local until a contract change adds it.
 */
export async function semanticSearch(q: string, kind?: string, signal?: AbortSignal): Promise<SemanticResults> {
  let res: Response;
  try {
    res = await fetch(new URL("api/search/semantic", document.baseURI), {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ q, ...(kind ? { kind } : {}), limit: 20 }),
      signal,
    });
  } catch (e) {
    if (e instanceof DOMException && e.name === "AbortError") throw e;
    throw new SemanticError("Cairn could not reach the server.");
  }
  if (!res.ok) {
    const body = (await res.json().catch(() => null)) as { message?: string } | null;
    throw new SemanticError(
      res.status === 404 ? "This build of Cairn has no semantic search yet." : (typeof body?.message === "string" && body.message ? body.message : `HTTP ${res.status}`),
    );
  }
  const body = (await res.json().catch(() => null)) as Partial<SemanticResults> | null;
  if (!body || !Array.isArray(body.nodes)) throw new SemanticError("The server answered with something Cairn cannot read.");
  return { reply: body.reply ?? null, nodes: body.nodes, ranked: body.ranked ?? 0 };
}
