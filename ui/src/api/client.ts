import type { components, paths } from "./schema";

export type Schemas = components["schemas"];

type Json<T> = T extends { content: { "application/json": infer B } } ? B : never;
type GetPath = {
  [P in keyof paths]: paths[P] extends { get: { parameters: { query?: unknown } } } ? P : never;
}[keyof paths];
type Ok<P extends GetPath> = paths[P] extends { get: { responses: { 200: infer R } } } ? Json<R> : never;
type Query<P extends GetPath> = paths[P] extends { get: { parameters: { query?: infer Q } } }
  ? NonNullable<Q>
  : never;

/** An error answered by the server: an `ErrorBody` plus the HTTP status. */
export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: Schemas["ErrorCode"] | "network",
    message: string,
  ) {
    super(message);
    this.name = "ApiError";
  }
}

/**
 * GET `api/...` relative to the page. The page lives at `/{token}/`, so the
 * relative URL carries the token without the UI ever reading it.
 */
export async function get<P extends GetPath>(
  path: P,
  query?: Query<P> & Record<string, unknown>,
  init?: RequestInit,
): Promise<Ok<P>> {
  const url = new URL(path.replace(/^\//, ""), document.baseURI);
  for (const [k, v] of Object.entries(query ?? {})) {
    if (v !== undefined && v !== null) url.searchParams.set(k, String(v));
  }
  // Mock mode: a `?mock=<variant>` on the page is forwarded to every request.
  const mock = new URLSearchParams(location.search).get("mock");
  if (mock && !url.searchParams.has("mock")) url.searchParams.set("mock", mock);

  let res: Response;
  try {
    res = await fetch(url, init);
  } catch (e) {
    throw new ApiError(0, "network", e instanceof Error ? e.message : "network error");
  }
  if (!res.ok) {
    const body = (await res.json().catch(() => null)) as Schemas["ErrorBody"] | null;
    throw new ApiError(res.status, body?.code ?? "internal", body?.message ?? res.statusText);
  }
  return (await res.json()) as Ok<P>;
}

export const api = {
  getRepo: () => get("/api/repo"),
};
