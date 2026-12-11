import type { components, paths } from "./schema";

export type Schemas = components["schemas"];

type Json<T> = T extends { content: { "application/json": infer B } } ? B : never;
type JsonOk<O> = O extends { responses: { 200: infer R } } ? Json<R> : never;

/** Paths whose method answers `200` with `application/json` (not the event stream). */
type JsonPath<M extends "get" | "post"> = {
  [P in keyof paths]: paths[P] extends { [K in M]: infer O } ? ([JsonOk<O>] extends [never] ? never : P) : never;
}[keyof paths];
type GetPath = JsonPath<"get">;
type PostPath = JsonPath<"post">;

type Op<P extends keyof paths, M extends "get" | "post"> = paths[P] extends { [K in M]: infer O } ? O : never;
type QueryOf<O> = O extends { parameters: { query?: infer Q } } ? NonNullable<Q> : never;
type BodyOf<O> = O extends { requestBody: { content: { "application/json": infer B } } } ? B : never;

/** The query argument: required when the operation has a required parameter, absent when it has none. */
type QueryArgs<Q> = [Q] extends [never]
  ? [query?: undefined, init?: RequestInit]
  : // eslint-disable-next-line @typescript-eslint/no-empty-object-type
    {} extends Q
    ? [query?: Q, init?: RequestInit]
    : [query: Q, init?: RequestInit];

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

function buildUrl(path: string, query: object | undefined): URL {
  // The page lives at `/{token}/`, so a relative URL carries the token without the UI reading it.
  const url = new URL(path.replace(/^\//, ""), document.baseURI);
  for (const [k, v] of Object.entries(query ?? {})) {
    if (v !== undefined && v !== null) url.searchParams.set(k, String(v));
  }
  // Mock mode (dev only): a `?mock=<variant>` on the page is forwarded to every request.
  if (import.meta.env.DEV) {
    const mock = new URLSearchParams(location.search).get("mock");
    if (mock && !url.searchParams.has("mock")) url.searchParams.set("mock", mock);
  }
  return url;
}

async function send<T>(url: URL, init: RequestInit | undefined): Promise<T> {
  let res: Response;
  try {
    res = await fetch(url, init);
  } catch (e) {
    if (e instanceof DOMException && e.name === "AbortError") throw e;
    throw new ApiError(0, "network", e instanceof Error ? e.message : "network error");
  }
  if (!res.ok) {
    const body = (await res.json().catch(() => null)) as Schemas["ErrorBody"] | null;
    throw new ApiError(res.status, body?.code ?? "internal", body?.message ?? res.statusText);
  }
  try {
    return (await res.json()) as T;
  } catch {
    throw new ApiError(res.status, "internal", "response body is not JSON");
  }
}

/** GET `api/...` relative to the page. */
export function get<P extends GetPath>(
  path: P,
  ...[query, init]: QueryArgs<QueryOf<Op<P, "get">>>
): Promise<JsonOk<Op<P, "get">>> {
  return send(buildUrl(path, query), init);
}

type PostListener = (path: PostPath) => void;
const postListeners = new Set<PostListener>();

/**
 * Be told of every POST the server accepted, by its path: a view that shows
 * what another one writes (the canvas's progress marks, after the path player
 * or the tour records a step) reloads then. Returns a function that stops it.
 */
export function onPosted(listener: PostListener): () => void {
  postListeners.add(listener);
  return () => void postListeners.delete(listener);
}

/** POST a JSON body to `api/...` relative to the page. */
export async function post<P extends PostPath>(
  path: P,
  body: BodyOf<Op<P, "post">>,
  init?: RequestInit,
): Promise<JsonOk<Op<P, "post">>> {
  const headers = new Headers(init?.headers);
  if (!headers.has("Content-Type")) headers.set("Content-Type", "application/json");
  const out = await send<JsonOk<Op<P, "post">>>(buildUrl(path, undefined), {
    ...init,
    method: "POST",
    headers,
    body: JSON.stringify(body),
  });
  for (const l of postListeners) {
    try {
      l(path);
    } catch {
      /* a listener's failure is its own; the caller has its answer */
    }
  }
  return out;
}

export const api = {
  getRepo: () => get("/api/repo"),
};
