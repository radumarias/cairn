/** The states of one thing: where they stand, the arrows between them, and which moves are open. */
import type { LifeMove, LifeState } from "./data";

/** The moves from a state, for something that has been in the states of `seen`. */
export const openMoves = (moves: readonly LifeMove[], now: string, seen: readonly string[]): LifeMove[] =>
  moves.filter((m) => m.from === now && (!m.before || !seen.includes(m.before)) && (!m.after || seen.includes(m.after)));

export interface Machine {
  /** The size of a state. */
  w: number;
  h: number;
  /** The top left corner of each. */
  at: Map<string, readonly [x: number, y: number]>;
}

const TALL = 74;

/** A wide drawing keeps the columns and rows it was given. A narrow one puts the states in a ring of two columns. */
export function placeStates(states: readonly LifeState[], w: number, h: number): Machine {
  const slim = w < 560;
  const cols = 1 + Math.max(1, ...states.map((s) => s.column));
  const rows = 1 + Math.max(1, ...states.map((s) => s.row));
  if (slim) {
    const bw = Math.min(210, (w - 40) / 2);
    const spot = (column: number, row: number, of: number) => [column ? w - bw - 8 : 8, 14 + (row * (h - TALL - 28)) / Math.max(1, of - 1)] as const;
    // Clockwise around the middle, from the left.
    const turn = (s: LifeState) => (Math.atan2(s.row - (rows - 1) / 2, s.column - (cols - 1) / 2) + 3 * Math.PI) % (2 * Math.PI);
    const ring = [...states].sort((a, b) => turn(a) - turn(b));
    const half = Math.ceil(ring.length / 2);
    return { w: bw, h: TALL, at: new Map(ring.map((s, i) => [s.id, i === 0 ? spot(0, 0, half) : i <= half ? spot(1, i - 1, half) : spot(0, ring.length - i, half)])) };
  }
  const bw = Math.min(210, (w - 120) / cols);
  return { w: bw, h: TALL, at: new Map(states.map((s) => [s.id, [16 + (s.column * (w - bw - 32)) / (cols - 1), 16 + (s.row * (h - TALL - 32)) / (rows - 1)]])) };
}

/** A bent arrow from the edge of one state to the edge of another, and its tip. */
export function bend(m: Machine, from: string, to: string, slim: boolean): { d: string; tip: string } | null {
  const a = m.at.get(from);
  const b = m.at.get(to);
  if (!a || !b) return null;
  const [x0, y0] = [a[0] + m.w / 2, a[1] + m.h / 2];
  const [x1, y1] = [b[0] + m.w / 2, b[1] + m.h / 2];
  // One above the other: more of a bend, so that there and back do not touch.
  const much = Math.abs(x1 - x0) < 1 ? (slim ? 0.08 : 0.2) : slim ? 0.12 : 0.16;
  const mx = (x0 + x1) / 2 + (y1 - y0) * much;
  const my = (y0 + y1) / 2 - (x1 - x0) * much;
  const edge = (x: number, y: number) => {
    const [dx, dy] = [mx - x, my - y];
    const k = Math.min((m.w / 2 + 5) / Math.max(1, Math.abs(dx)), (m.h / 2 + 5) / Math.max(1, Math.abs(dy)));
    return [x + dx * k, y + dy * k] as const;
  };
  const s = edge(x0, y0);
  const e = edge(x1, y1);
  const turn = Math.atan2(e[1] - my, e[0] - mx);
  const barb = (by: number) => `${e[0] - Math.cos(turn + by) * 9} ${e[1] - Math.sin(turn + by) * 9}`;
  return { d: `M${s[0]} ${s[1]}Q${mx} ${my} ${e[0]} ${e[1]}`, tip: `M${barb(-0.5)}L${e[0]} ${e[1]}L${barb(0.5)}` };
}
