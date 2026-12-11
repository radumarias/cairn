import { expect, it } from "vitest";
import type { Schemas } from "../../api/client";
import { nodeAt } from "./citations";

const n = (id: string, file: string, start: number, end: number) => ({ id, file, span: { start, end } }) as Schemas["Node"];

it("picks the tightest node holding the line in that file", () => {
  const nodes = [n("big", "a.rs", 1, 50), n("small", "a.rs", 10, 12), n("other", "b.rs", 10, 12)];
  expect(nodeAt(nodes, "a.rs", 11)?.id).toBe("small");
  expect(nodeAt(nodes, "a.rs", 30)?.id).toBe("big");
  expect(nodeAt(nodes, "a.rs", 60)).toBeNull();
  expect(nodeAt(nodes, "c.rs", 11)).toBeNull();
});
