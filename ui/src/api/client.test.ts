import { afterEach, expect, it, vi } from "vitest";
import { ApiError, get } from "./client";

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
