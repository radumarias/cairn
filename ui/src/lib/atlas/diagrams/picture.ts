/** What a click on the big picture leads to, and how its arrows run. */
import type { Schemas } from "../../../api/client";

/** The stop that is about a box: the one it stands first in, else the first that tells it beside others. -1 when none does. */
export function stopOfBox(stops: readonly { boxes: readonly string[] }[], id: string): number {
  const own = stops.findIndex((s) => s.boxes[0] === id);
  return own >= 0 ? own : stops.findIndex((s) => s.boxes.includes(id));
}

/** Where the boxes stand: the left edge, the width of a column, and the top of a row. */
export interface Grid {
  left: number;
  unit: number;
  row: number;
  gap: number;
  y: (row: number) => number;
}

type Place = Pick<Schemas["PictureBox"], "row" | "column" | "width">;

/** The line from box `a` to box `b`, and the tip at its end. Straight where one stands over the other, else with a bend beside the row of `a`. */
export function arrowBetween(a: Place, b: Place, { left, unit, row, gap, y }: Grid): { d: string; tip: string } {
  const from = Math.max(a.column, b.column);
  const to = Math.min(a.column + a.width, b.column + b.width);
  // Beside each other, each end is in the half of its box that is nearer to the other.
  const near = (p: Place, right: boolean) => p.column + p.width * (right ? 0.75 : 0.25);
  const apart = to - from < 0.01;
  const x0 = left + unit * (apart ? near(a, b.column > a.column) : (from + to) / 2);
  const x1 = left + unit * (apart ? near(b, b.column < a.column) : (from + to) / 2);
  // An arrow leaves on the side of the row it goes to, and one along a row below it.
  const down = b.row > a.row;
  const y0 = b.row < a.row ? y(a.row) : y(a.row) + row;
  const y1 = down ? y(b.row) - 2 : y(b.row) + row + 2;
  const bend = b.row < a.row ? y0 - gap / 2 : y0 + gap / 2;
  const d = apart ? `M${x0} ${y0}V${bend}H${x1}V${y1}` : `M${x0} ${y0}V${y1}`;
  return { d, tip: down ? `M${x1 - 5} ${y1 - 6}l5 6 5-6` : `M${x1 - 5} ${y1 + 6}l5-6 5 6` };
}
