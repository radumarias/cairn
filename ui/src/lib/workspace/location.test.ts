import { describe, expect, it } from "vitest";
import { NO_SELECTION, nodeHash, parseLocation, viewHash } from "./location";

describe("parseLocation", () => {
  it("reads node links in both forms", () => {
    expect(parseLocation("#/node?id=a%3A%3Ab")).toEqual({ node: "a::b" });
    expect(parseLocation("#/node/src_main_main")).toEqual({ node: "src_main_main" });
    expect(parseLocation("#/node/a%2Fb")).toEqual({ node: "a/b" });
    expect(parseLocation("#/node/a/b")).toEqual({ node: "a/b" });
    expect(parseLocation("#/node")).toEqual({ node: null });
    expect(parseLocation("#/node/%E0%A4%A")).toEqual({ node: "%E0%A4%A" });
  });

  it("reads the view and a map selection", () => {
    expect(parseLocation("#/map?in=mod%3Asrc&node=x")).toEqual({ view: "map", node: "x" });
    // The map with no node selected: the workspace selects nothing either.
    expect(parseLocation("#/map")).toEqual({ view: "map", node: null });
    expect(parseLocation("#/map?item=area%3A1")).toEqual({ view: "map", node: null });
    expect(parseLocation("#/trace?from=a&to=b")).toEqual({ view: "trace" });
    expect(parseLocation("#/start")).toEqual({ view: "start" });
  });

  it("says nothing for an empty fragment", () => {
    expect(parseLocation("")).toEqual({});
    expect(parseLocation("#/")).toEqual({});
  });

  it("round-trips the links it writes", () => {
    expect(parseLocation(nodeHash("weird id&=?/"))).toEqual({ node: "weird id&=?/" });
    expect(parseLocation(viewHash("trace"))).toEqual({ view: "trace" });
    expect(parseLocation(NO_SELECTION)).toEqual({ node: null });
  });
});
