/** What a click on the big picture leads to. */

/** The stop that is about a box: the one it stands first in, else the first that tells it beside others. -1 when none does. */
export function stopOfBox(stops: readonly { boxes: readonly string[] }[], id: string): number {
  const own = stops.findIndex((s) => s.boxes[0] === id);
  return own >= 0 ? own : stops.findIndex((s) => s.boxes.includes(id));
}
