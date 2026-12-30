/** What a click on the big picture leads to, and how its arrows run. */
import type { Schemas } from "../../../api/client";
import type { Held } from "./packages";

/** The stop that is about a box: the one it stands first in, else the first that tells it beside others. -1 when none does. */
export function stopOfBox(stops: readonly { boxes: readonly string[] }[], id: string): number {
  const own = stops.findIndex((s) => s.boxes[0] === id);
  return own >= 0 ? own : stops.findIndex((s) => s.boxes.includes(id));
}

/** Where the boxes stand: the left edge, the width of a column, the space between two rows, and the height and the top of a row. */
export interface Grid {
  left: number;
  unit: number;
  row: (row: number) => number;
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
  const y0 = b.row < a.row ? y(a.row) : y(a.row) + row(a.row);
  const y1 = down ? y(b.row) - 2 : y(b.row) + row(b.row) + 2;
  const bend = b.row < a.row ? y0 - gap / 2 : y0 + gap / 2;
  const d = apart ? `M${x0} ${y0}V${bend}H${x1}V${y1}` : `M${x0} ${y0}V${y1}`;
  return { d, tip: down ? `M${x1 - 5} ${y1 - 6}l5 6 5-6` : `M${x1 - 5} ${y1 + 6}l5-6 5 6` };
}

/** How many lines a text takes that breaks between its words. */
function linesOf(text: string, width: number, letter: number): number {
  let lines = 1;
  let x = 0;
  for (const word of text.split(" ")) {
    if (x && x + word.length * letter > width) {
      lines++;
      x = 0;
    }
    x += (word.length + 1) * letter;
  }
  return lines;
}

/** The height that a box needs on a phone, where it has only its title. */
export const slimHeight = (title: string, width: number): number => 4 + 17 * linesOf(title, width - 35, 7.4);

/** The space around a name in a box. This, the height of a line and the width of a name are those of `.box .held i` in drawings.css. */
const SPACE = 4;
/** A line of the names in a box, with the space below it. */
const NAMES = 19 + SPACE;

/** The height that a box of this width needs for its title, its summary (up to two lines) and `lines` lines of names. */
export function boxHeight(title: string, summary: string, width: number, lines: number): number {
  const room = width - 48;
  // A narrow box has its title on one line, and one line of the summary.
  const head = width < 160 ? 18 : 20 * linesOf(title, room, 8.2);
  const said = summary ? 18 * Math.min(width < 220 ? 1 : 2, linesOf(summary, room, 6.6)) : 0;
  return 16 + head + said + (lines ? 6 + lines * NAMES : 0);
}

/** The width of a name in a box. */
const widthOf = (name: string) => name.length * 6.8 + 14;

/** As many names as fit into `most` lines of this width, and how many there are beside them. */
export function fitHeld(held: readonly Held[], width: number, most: number): { shown: Held[]; more: number; lines: number } {
  const more = widthOf("+999");
  const shown: Held[] = [];
  let line = 1;
  let x = 0;
  for (const [i, h] of held.entries()) {
    const w = Math.min(width, widthOf(h.name));
    // The last line keeps room for the number of those that are not shown.
    const room = line === most && i < held.length - 1 ? width - more - SPACE : width;
    if (x && x + w > room) {
      if (line === most) break;
      line++;
      x = 0;
    }
    shown.push(h);
    x += w + SPACE;
  }
  const left = held.length - shown.length;
  // A long name can leave no room for the number of the others.
  if (left && x + more > width) line++;
  return { shown, more: left, lines: held.length ? line : 0 };
}
