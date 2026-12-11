import { describe, expect, it } from "vitest";
import { routeFor, routes } from "./routes";

describe("routeFor", () => {
  it("reads the fragment", () => {
    expect(routeFor("#/map").id).toBe("map");
    expect(routeFor("#/trace?from=a").id).toBe("trace");
    expect(routeFor("#/settings").id).toBe("settings");
  });
  it("falls back to Start here", () => {
    expect(routeFor("").id).toBe("start");
    expect(routeFor("#/nope").id).toBe("start");
  });
  it("has the eight views", () => {
    expect(routes.map((r) => r.label)).toEqual([
      "Start here", "Map", "Paths", "Trace", "Ask", "Change prep", "Progress", "Settings",
    ]);
  });
});

it("reaches the node view by link without a nav entry", () => {
  expect(routeFor("#/node?id=a").id).toBe("node");
});
