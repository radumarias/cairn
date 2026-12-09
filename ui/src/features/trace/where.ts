import type { Schemas } from "../../api/client";

/** `file:line` for a node, or just the file when the graph gave no span. */
export function where(n: Schemas["Node"]): string {
  if (!n.file) return "no file";
  return n.span ? `${n.file}:${n.span.start}` : n.file;
}
