import { readdirSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { apiPath, operationIds, resolveMock } from "./plugin.ts";

describe("mock plugin", () => {
  const ids = operationIds();

  it("maps every API path to an operationId", () => {
    expect(ids.get("GET /api/repo")).toBe("getRepo");
    expect(ids.get("GET /api/events")).toBe("streamEvents");
    expect(ids.size).toBeGreaterThanOrEqual(8);
  });

  it("tells a GET from a POST on one path", () => {
    expect(ids.get("GET /api/progress")).toBe("getProgress");
    expect(ids.get("POST /api/progress")).toBe("markProgress");
  });

  it("matches paths of more than one segment after /api/, with or without a token", () => {
    expect(apiPath("/api/progress/export")).toBe("/api/progress/export");
    expect(apiPath("/tok123/api/progress/import")).toBe("/api/progress/import");
    expect(apiPath("/api/repo")).toBe("/api/repo");
    expect(apiPath("/assets/app.js")).toBeUndefined();
    expect(ids.get(`POST ${apiPath("/api/progress/export")}`)).toBe("exportProgress");
    expect(ids.get(`GET ${apiPath("/tok/api/team")}`)).toBe("getTeam");
  });

  it("serves the default fixture of every operation", () => {
    for (const id of new Set(ids.values())) {
      expect(resolveMock(id, null), id).not.toBeNull();
    }
  });

  it("serves variants, errors and the event stream", () => {
    expect(resolveMock("getNode", "external")?.status).toBe(200);
    const err = resolveMock("getNode", "error.not_found");
    expect(err?.status).toBe(404);
    expect(JSON.parse(err?.body ?? "{}").code).toBe("not_found");
    expect(resolveMock("streamEvents", null)?.type).toBe("text/event-stream");
    expect(resolveMock("getNode", "nope")).toBeNull();
    expect(resolveMock("getNode", "error.../../Cargo")).toBeNull();
    expect(resolveMock("getNode", "../getRepo")).toBeNull();
    expect(resolveMock("markProgress", "request")).toBeNull();
  });

  it("knows an operation for every non-request fixture", () => {
    const names = new Set(ids.values());
    const dir = resolve(__dirname, "../../fixtures/api");
    for (const f of readdirSync(dir)) {
      if (f.startsWith("error.") || f.includes(".request.")) continue;
      expect(names.has(f.split(".")[0] ?? ""), f).toBe(true);
    }
  });
});
