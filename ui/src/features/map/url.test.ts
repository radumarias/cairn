import { describe, expect, it } from "vitest";
import { routeFor } from "../../lib/routes";
import { mapHash, mapHref, parseMapHash } from "./url";

describe("map URL", () => {
  it("round-trips a frame and a selected node, whatever the characters in the ids", () => {
    const loc = { frame: "file:src/a b&c.rs", node: "weird id?#=&", item: null };
    const h = mapHash(loc);
    expect(routeFor(h).id).toBe("map");
    expect(parseMapHash(h)).toEqual(loc);
  });

  it("round-trips an item with no node", () => {
    const loc = { frame: null, node: null, item: "area:serving" };
    expect(mapHash(loc)).toBe("#/map?item=area%3Aserving");
    expect(parseMapHash(mapHash(loc))).toEqual(loc);
  });

  it("links to a node", () => {
    expect(mapHref("router_router_route")).toBe("#/map?node=router_router_route");
    expect(parseMapHash("#/map")).toEqual({ frame: null, node: null, item: null });
  });

  it("prefers the node when both are given", () => {
    expect(parseMapHash("#/map?node=a&item=b")).toEqual({ frame: null, node: "a", item: null });
  });
});
