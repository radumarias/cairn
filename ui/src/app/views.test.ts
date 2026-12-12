import { describe, expect, it } from "vitest";
import { viewById } from "./views";
import type { Crumb } from "../lib/workspace";

const href = (c: Crumb) => viewById("map")!.crumbHref!(c);
const crumb = (id: string, level: Crumb["level"], node: string | null = null): Crumb => ({ id, level, label: id, node });

describe("the map's crumbHref", () => {
  it("opens the whole graph from the system crumb and from a single repository's root", () => {
    expect(href(crumb("system", "system"))).toBe("#/map");
    expect(href(crumb("repo", "repo"))).toBe("#/map");
  });
  it("frames a repository of a system", () => {
    expect(href(crumb("repo:core", "repo"))).toBe("#/map?in=repo%3Acore");
  });
  it("selects an area at the top and a node by its node", () => {
    expect(href(crumb("area:x", "area"))).toBe("#/map?item=area%3Ax");
    expect(href(crumb("file:a", "file", "n1"))).toBe("#/map?node=n1");
  });
});
