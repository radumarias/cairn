/** The sample codebase of `fixtures/api` for the tests of the Learn, Explore and Flows views. */
import atlas from "../../../../fixtures/api/getAtlas.json";
import graphTrail from "../../../../fixtures/api/getTrail.json";
import writtenTrail from "../../../../fixtures/api/getTrail.written.json";
import { Codebase, type Atlas, type Trail } from "./codebase";

/** `written`: with the chapters of a trail file, else with those made from the graph alone. */
export function sample(kind: "written" | "graph" = "written", change?: (atlas: Atlas, trail: Trail) => void): Codebase {
  const a = structuredClone(atlas) as Atlas;
  const t = structuredClone(kind === "written" ? writtenTrail : graphTrail) as Trail;
  change?.(a, t);
  return new Codebase(a, t);
}

/** jsdom has no layout: gives every element this size, so that the drawings draw. Returns what undoes it. */
export function sized(w: number, h: number): () => void {
  const had = ["clientWidth", "clientHeight"].map((k) => [k, Object.getOwnPropertyDescriptor(Element.prototype, k)!] as const);
  Object.defineProperty(Element.prototype, "clientWidth", { configurable: true, get: () => w });
  Object.defineProperty(Element.prototype, "clientHeight", { configurable: true, get: () => h });
  return () => had.forEach(([k, d]) => Object.defineProperty(Element.prototype, k, d));
}
