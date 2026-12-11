import { describe, expect, it } from "vitest";
import { parsePathsHash, pathHref } from "./url";

describe("path urls", () => {
  it("builds the agreed shape", () => {
    expect(pathHref("follow-request")).toBe("#/paths?id=follow-request");
    expect(pathHref("follow-request", 2)).toBe("#/paths?id=follow-request&step=2");
    expect(pathHref("task:a b", 0)).toBe("#/paths?id=task%3Aa+b&step=0");
  });
  it("round-trips and ignores a bad step", () => {
    expect(parsePathsHash(pathHref("task:a b", 3))).toEqual({ id: "task:a b", step: 3 });
    expect(parsePathsHash("#/paths")).toEqual({ id: null, step: null });
    expect(parsePathsHash("#/paths?id=x&step=-1")).toEqual({ id: "x", step: null });
  });
});
