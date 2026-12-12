import { expect, it } from "vitest";
import detail from "../../../../fixtures/api/getNode.json";
import repo from "../../../../fixtures/api/getRepo.json";
import type { Schemas } from "../../api/client";
import { buildTrail, rootTrail } from "./trail";

const ancestors = (detail as Schemas["NodeDetail"]).ancestors;

it("runs repository, area, module, file, then the enclosing symbols", () => {
  const trail = buildTrail(repo as Schemas["RepoSummary"], ancestors);
  expect(trail.map((c) => [c.level, c.label])).toEqual([
    ["repo", "pebble"],
    ["area", "server and router"],
    // The package carries the repository's name, so it is left out.
    ["module", "src"],
    ["file", "router.rs"],
    ["symbol", "Router<S>"],
    ["symbol", ".route()"],
  ]);
  expect(trail.at(-1)!.node).toBe("router_router_route");
  expect(trail[3]!.node).toBe("router_rs");
  expect(trail[1]!.id).toBe("area:serving");
});

it("keeps a package that is named differently and works without areas", () => {
  const trail = buildTrail({ name: "workspace", areas: [] }, ancestors);
  expect(trail.map((c) => c.level)).toEqual(["repo", "package", "module", "file", "symbol", "symbol"]);
});

it("is empty for a node outside the hierarchy", () => {
  expect(buildTrail(repo as Schemas["RepoSummary"], [])).toEqual([]);
});

it("has a root-only form", () => {
  expect(rootTrail({ name: "pebble", root: "repo" })).toEqual([{ id: "repo", level: "repo", label: "pebble", node: null }]);
});

it("keeps the package step when the package is the node asked for", () => {
  const pkg = ancestors.slice(0, 2);
  const trail = buildTrail(repo as Schemas["RepoSummary"], pkg);
  expect(trail.map((c) => c.level)).toEqual(["repo", "package"]);
});

it("reads a repository under a system root as a package until the breadcrumb learns the level", () => {
  const at = (id: string, level: Schemas["HierarchyLevel"], label: string, parent: string | null): Schemas["HierarchyItem"] => ({
    id,
    level,
    label,
    parent,
    node: null,
    children: [],
    counts: [],
  });
  const trail = buildTrail({ name: "notes", areas: [] }, [
    at("system", "system", "notes", null),
    at("repo:core", "repo", "core", "system"),
    at("file:core/src/lib.rs", "file", "lib.rs", "repo:core"),
  ]);
  expect(trail.map((c) => [c.level, c.label])).toEqual([
    ["repo", "notes"],
    ["package", "core"],
    ["file", "lib.rs"],
  ]);
});
