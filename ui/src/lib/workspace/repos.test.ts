import { expect, it } from "vitest";
import hierarchy from "../../../../fixtures/api/getHierarchy.system.json";
import system from "../../../../fixtures/api/getRepo.system.json";
import single from "../../../../fixtures/api/getRepo.json";
import type { Schemas } from "../../api/client";
import { isSystem, repoLinks, repoOf, repoOfArea, repoOfFile, repoOfItem } from "./repos";

const repos = (system as Schemas["RepoSummary"]).repos;

it("says whether a summary is a system", () => {
  expect(isSystem(system as Schemas["RepoSummary"])).toBe(true);
  expect(isSystem(single as Schemas["RepoSummary"])).toBe(false);
});

it("finds the repository of an item, an area and a file", () => {
  expect(repoOfItem(repos, "repo:core")?.name).toBe("core");
  expect(repoOfArea(repos, "area:file:cli/src/main.rs")?.name).toBe("cli");
  expect(repoOfFile(repos, "core/src/store.rs")?.name).toBe("core");
  expect(repoOf(repos, "repo:cli")?.name).toBe("cli");
  expect(repoOf(repos, "area:file:core/src/lib.rs")?.name).toBe("core");
});

it("finds nothing outside a system or for an unknown name", () => {
  expect(repoOfFile([], "src/main.rs")).toBeNull();
  expect(repoOfFile(repos, "other/src/main.rs")).toBeNull();
  expect(repoOfFile(repos, "coreish/x.rs")).toBeNull();
  expect(repoOf(repos, "file:core/src/lib.rs")).toBeNull();
  expect(repoOfItem(undefined, "repo:cli")).toBeNull();
});

it("counts depends on and used by per other repository, and keeps same_type_as out of both", () => {
  const links = [
    ...(hierarchy as Schemas["HierarchyView"]).links,
    { source: "repo:core", target: "repo:cli", relation: "same_type_as", count: 4, confidence: "INFERRED" as const },
  ];
  expect(repoLinks("repo:cli", links)).toEqual({
    dependsOn: [{ repo: "repo:core", count: 6 }],
    usedBy: [],
    sharesTypes: [{ repo: "repo:core", count: 4 }],
  });
  expect(repoLinks("repo:core", links)).toEqual({
    dependsOn: [],
    usedBy: [{ repo: "repo:cli", count: 6 }],
    sharesTypes: [{ repo: "repo:cli", count: 4 }],
  });
});
