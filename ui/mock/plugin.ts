import { existsSync, readFileSync } from "node:fs";
import type { IncomingMessage, ServerResponse } from "node:http";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parse } from "yaml";
import type { Plugin } from "vite";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../..");

const STATUS: Record<string, number> = {
  invalid_request: 400,
  unauthorized: 401,
  not_found: 404,
  internal: 500,
};

/** `GET /api/repo` -> `getRepo`, read from the contract so the two cannot drift. */
export function operationIds(specPath = resolve(root, "api/openapi.yaml")): Map<string, string> {
  const spec = parse(readFileSync(specPath, "utf8")) as {
    paths: Record<string, Record<string, { operationId?: string }>>;
  };
  const ids = new Map<string, string>();
  for (const [path, methods] of Object.entries(spec.paths)) {
    for (const [method, op] of Object.entries(methods)) {
      if (op.operationId) ids.set(`${method.toUpperCase()} ${path}`, op.operationId);
    }
  }
  return ids;
}

export interface MockResponse {
  status: number;
  type: string;
  body: string;
}

/**
 * Resolve a request to a fixture. `variant` picks `<operationId>.<variant>.json`;
 * `error.<code>` picks `fixtures/api/error.<code>.json` with that code's status.
 */
export function resolveMock(
  operationId: string,
  variant: string | null,
  fixtures = resolve(root, "fixtures/api"),
): MockResponse | null {
  if (variant === "") variant = null;
  // A variant is a file-name part, never a path.
  if (variant !== null && !/^[A-Za-z0-9_-]+(\.[A-Za-z0-9_-]+)*$/.test(variant)) return null;
  // `<operationId>.request.json` fixtures are request bodies, not responses.
  if (variant?.split(".").includes("request")) return null;
  if (variant?.startsWith("error.")) {
    const file = resolve(fixtures, `${variant}.json`);
    if (!existsSync(file)) return null;
    const code = variant.slice("error.".length);
    return { status: STATUS[code] ?? 503, type: "application/json", body: readFileSync(file, "utf8") };
  }
  const stem = variant ? `${operationId}.${variant}` : operationId;
  for (const [ext, type] of [
    ["json", "application/json"],
    ["sse", "text/event-stream"],
  ] as const) {
    const file = resolve(fixtures, `${stem}.${ext}`);
    if (existsSync(file)) return { status: 200, type, body: readFileSync(file, "utf8") };
  }
  return null;
}

/** Write the fixture, then hold the stream open with keep-alive comments so EventSource does not reconnect. */
function respondStream(res: ServerResponse, body: string) {
  res.statusCode = 200;
  res.setHeader("Content-Type", "text/event-stream");
  res.setHeader("Cache-Control", "no-store");
  res.flushHeaders();
  res.write(body);
  const timer = setInterval(() => res.write(": keep-alive\n\n"), 15_000);
  res.on("close", () => clearInterval(timer));
}

function respond(res: ServerResponse, status: number, type: string, body: string) {
  res.statusCode = status;
  res.setHeader("Content-Type", type);
  res.setHeader("Cache-Control", "no-store");
  res.end(body);
}

/** The contract path of a request path: `/api/x` and `/{token}/api/x`, with any number of segments after `/api/`. */
export function apiPath(pathname: string): string | undefined {
  return /^(?:\/[^/]+)?(\/api\/.+)$/.exec(pathname)?.[1];
}

/** Vite dev middleware that answers the API from `fixtures/api/`. */
export function mockApi(): Plugin {
  const ids = operationIds();
  return {
    name: "cairn-mock-api",
    configureServer(server) {
      server.middlewares.use((req: IncomingMessage, res: ServerResponse, next: () => void) => {
        const url = new URL(req.url ?? "/", "http://mock.local");
        const path = apiPath(url.pathname);
        const operationId = path ? ids.get(`${req.method === "HEAD" ? "GET" : req.method} ${path}`) : undefined;
        if (!operationId) return next();
        const mock = resolveMock(operationId, url.searchParams.get("mock"));
        if (!mock) {
          return respond(
            res,
            404,
            "application/json",
            JSON.stringify({ code: "not_found", message: `no mock for ${operationId}` }),
          );
        }
        if (mock.type === "text/event-stream") respondStream(res, mock.body);
        else respond(res, mock.status, mock.type, mock.body);
      });
    },
  };
}
