import { afterEach, expect, it, vi } from "vitest";
import { ApiError, get, onPosted, post } from "./client";

afterEach(() => vi.unstubAllGlobals());

it("requests a path relative to the page and passes query parameters", async () => {
  const f = vi.fn(async () => new Response("{}", { status: 200 }));
  vi.stubGlobal("fetch", f);
  await get("/api/node", { id: "a/b c" });
  const url = new URL(String((f.mock.calls[0] as unknown[])[0]));
  expect(url.pathname.endsWith("/api/node")).toBe(true);
  expect(url.searchParams.get("id")).toBe("a/b c");
});

it("turns an ErrorBody into an ApiError", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response(JSON.stringify({ code: "not_found", message: "gone" }), { status: 404 })),
  );
  await expect(get("/api/repo")).rejects.toMatchObject({ status: 404, code: "not_found", message: "gone" });
  await expect(get("/api/repo")).rejects.toBeInstanceOf(ApiError);
});

it("turns a non-JSON 2xx body into an internal ApiError", async () => {
  vi.stubGlobal("fetch", vi.fn(async () => new Response("<html>", { status: 200 })));
  await expect(get("/api/repo")).rejects.toMatchObject({ status: 200, code: "internal" });
});

it("rethrows an abort instead of calling it a network error", async () => {
  const abort = new DOMException("aborted", "AbortError");
  vi.stubGlobal("fetch", vi.fn(async () => Promise.reject(abort)));
  await expect(get("/api/repo")).rejects.toBe(abort);
});

it("reports a failed fetch as a network ApiError", async () => {
  vi.stubGlobal("fetch", vi.fn(async () => Promise.reject(new TypeError("down"))));
  await expect(get("/api/repo")).rejects.toMatchObject({ status: 0, code: "network" });
});

it("posts a JSON body", async () => {
  const f = vi.fn(async () => new Response("{}", { status: 200 }));
  vi.stubGlobal("fetch", f);
  await post("/api/progress", { node: "a", status: "seen" } as never);
  const init = (f.mock.calls[0] as unknown[])[1] as RequestInit;
  expect(init.method).toBe("POST");
  expect(init.body).toBe('{"node":"a","status":"seen"}');
});

it("tells onPosted listeners of a POST the server accepted, and not of one it refused", async () => {
  const seen: string[] = [];
  const stop = onPosted((p) => seen.push(p));
  vi.stubGlobal("fetch", vi.fn(async () => new Response("{}", { status: 200 })));
  await post("/api/checkpoint", { step: "s", answer: ["a"] } as never);
  vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify({ code: "not_found", message: "no" }), { status: 404 })));
  await expect(post("/api/progress", { step: "s" } as never)).rejects.toBeInstanceOf(ApiError);
  stop();
  vi.stubGlobal("fetch", vi.fn(async () => new Response("{}", { status: 200 })));
  await post("/api/progress", { step: "s" } as never);
  expect(seen).toEqual(["/api/checkpoint"]);
});
