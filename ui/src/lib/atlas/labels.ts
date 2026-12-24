/** What the kinds of things are called on the page. An unknown one gets a name made from its own. */
import type { Schemas } from "../../api/client";

export type Category = Schemas["NodeCategory"];
export type Kind = Schemas["NodeKind"];

const CATEGORY: Record<Category, string> = { code: "Code", test: "Tests", config: "Config", docs: "Docs", infra: "Infra", data: "Data" };
/** The order in which the kinds of file are listed. */
export const CATEGORY_ORDER = Object.keys(CATEGORY) as Category[];

const KINDS: Record<Kind, string> = {
  file: "Files",
  module: "Modules",
  struct: "Structs and classes",
  enum: "Enums",
  variant: "Enum variants",
  trait: "Traits and interfaces",
  impl: "Impl blocks",
  function: "Functions",
  method: "Methods",
  const: "Constants",
  type: "Type aliases",
  macro: "Macros",
  test: "Tests",
  external: "Outside names",
  unknown: "Other names",
};
const KIND: Partial<Record<Kind, string>> = { const: "constant", impl: "impl block", external: "outside name", unknown: "name" };

const LEVEL = ["Simple", "Moderate", "Complex"];
const SURE = ["Read from the code", "Worked out", "Unclear"];
const AGE = ["In the last 3 days", "4 to 7 days ago", "Earlier", "Not known"];

// Links are grouped by what they mean to a reader.
const RELATION: Partial<Record<string, string>> = {
  calls: "Calls",
  indirect_call: "Calls",
  invokes: "Calls",
  imports: "Imports",
  imports_from: "Imports",
  re_exports: "Imports",
  dynamic_import: "Imports",
  references: "Uses a type",
  uses: "Uses a type",
  implements: "Builds on",
  inherits: "Builds on",
  extends: "Builds on",
  depends_on: "Depends on a package",
  declares: "Depends on a package",
  rationale_for: "Explains",
};
const VERB: Partial<Record<string, string>> = {
  Calls: "calls",
  Imports: "imports",
  "Uses a type": "uses a type",
  "Builds on": "builds on",
  "Depends on a package": "depends on",
  Explains: "explains",
};

const words = (id: string) => id.replace(/_/g, " ");
const upper = (s: string) => s.slice(0, 1).toUpperCase() + s.slice(1);

export const categoryName = (c: Category): string => CATEGORY[c] ?? upper(words(c));
export const kindsName = (k: Kind): string => KINDS[k] ?? upper(words(k));
export const kindName = (k: Kind): string => KIND[k] ?? words(k);
export const levelName = (level: number): string => LEVEL[level] ?? "Not rated";
export const sureName = (sure: number): string => SURE[sure] ?? "Unclear";
export const ageName = (age: number): string => AGE[age] ?? "Not known";
export const relationName = (r: string): string => RELATION[r] ?? upper(words(r));
/** `Calls` as said of two files: "calls". */
export const relationVerb = (label: string): string => VERB[label] ?? label.toLowerCase();

/** "3 files", "1 file". */
export const plural = (n: number, one: string, many = one + "s"): string => `${n.toLocaleString("en")} ${n === 1 ? one : many}`;

/** How sure a link is, as a number: 0 read from the code, 1 worked out, 2 unclear. */
export const sureOf = (c: Schemas["Confidence"] | null): number => (c === "INFERRED" ? 1 : c === "AMBIGUOUS" ? 2 : 0);

/** What is said beside a link that was not read straight from the code. `null` for one that was. */
export function sureText(sure: number, score: number | null | undefined): string | null {
  if (sure === 0) return null;
  return sure === 1 ? (typeof score === "number" ? `worked out, ${score.toFixed(2)}` : "worked out") : "unclear";
}

/** The kinds of link with the most of them first. */
export const mostOf = (relations: Record<string, number>): [label: string, n: number][] => Object.entries(relations).sort((a, b) => b[1] - a[1]);

/** "calls ×3, uses a type" */
export const usesText = (relations: Record<string, number>): string =>
  mostOf(relations)
    .slice(0, 2)
    .map(([r, n]) => `${relationVerb(r)}${n > 1 ? ` ×${n}` : ""}`)
    .join(", ");
