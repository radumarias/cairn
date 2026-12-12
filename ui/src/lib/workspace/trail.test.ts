import { expect, it } from "vitest";
import detail from "../../../../fixtures/api/getNode.json";
import repo from "../../../../fixtures/api/getRepo.json";
import system from "../../../../fixtures/api/getRepo.system.json";
import type { Schemas } from "../../api/client";
import { areaTrail, buildTrail, rootTrail } from "./trail";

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

const at = (id: string, level: Schemas["HierarchyLevel"], label: string, parent: string | null): Schemas["HierarchyItem"] => ({
  id,
  level,
  label,
  parent,
  node: null,
  children: [],
  counts: [],
});

it("runs system, repository, area, then down, in a system", () => {
  const trail = buildTrail({ name: "notes", areas: [{ id: "area:core", name: "lib", members: ["file:core/src/lib.rs"] }] }, [
    at("system", "system", "notes", null),
    at("repo:core", "repo", "core", "system"),
    at("pkg:core", "package", "notes-core", "repo:core"),
    at("file:core/src/lib.rs", "file", "lib.rs", "pkg:core"),
  ]);
  expect(trail.map((c) => [c.level, c.label])).toEqual([
    ["system", "notes"],
    ["repo", "core"],
    ["area", "lib"],
    ["package", "notes-core"],
    ["file", "lib.rs"],
  ]);
});

it("drops a package named after its repository, not after the system", () => {
  const items = [
    at("system", "system", "core", null),
    at("repo:core", "repo", "core", "system"),
    at("pkg:core", "package", "core", "repo:core"),
    at("file:core/a.rs", "file", "a.rs", "pkg:core"),
  ];
  expect(buildTrail({ name: "core", areas: [] }, items).map((c) => c.id)).toEqual(["system", "repo:core", "file:core/a.rs"]);
  // A package named after the system only is kept.
  const named = [items[0]!, at("repo:cli", "repo", "cli", "system"), at("pkg:cli", "package", "core", "repo:cli"), at("file:cli/a.rs", "file", "a.rs", "pkg:cli")];
  expect(buildTrail({ name: "core", areas: [] }, named).map((c) => c.id)).toEqual(["system", "repo:cli", "pkg:cli", "file:cli/a.rs"]);
});

it("ends at the repository for a repository item", () => {
  const trail = buildTrail({ name: "notes", areas: [] }, [at("system", "system", "notes", null), at("repo:core", "repo", "core", "system")]);
  expect(trail.map((c) => c.level)).toEqual(["system", "repo"]);
});

it("roots at the system when the summary has repositories, and puts an area under its repository", () => {
  const sys = system as Schemas["RepoSummary"];
  expect(rootTrail(sys)).toEqual([{ id: "system", level: "system", label: "notes", node: null }]);
  expect(areaTrail(sys, sys.areas[0]!).map((c) => [c.level, c.label])).toEqual([
    ["system", "notes"],
    ["repo", "cli"],
    ["area", "main"],
  ]);
  const one = repo as Schemas["RepoSummary"];
  expect(areaTrail(one, one.areas[0]!).map((c) => c.level)).toEqual(["repo", "area"]);
});
