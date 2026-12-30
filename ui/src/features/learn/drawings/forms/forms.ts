/** What the eight forms of a function share. */
import type { Anchor, Place } from "../../../../lib/atlas/codebase";
import type { By, FormsData, Spot } from "../data";

/** What every form is given. */
export interface FormProps {
  f: FormsData;
  onshow: (place: Place) => void;
}

/** The colour of a value: whose it is. */
export const WHO: Record<By, string> = { first: "g", second: "c", both: "b" };

/** Whether a citation holds: it points at one of the lines that were shown. */
export const shown = (of: Anchor, at: Spot): boolean =>
  !!at?.span && !!of.span && at.file === of.file && at.span.start >= of.span.start && at.span.end <= of.span.end;

/** A sentence stays when it has a citation and each of them holds. */
export const stays = (of: Anchor, lines: readonly Spot[]): boolean => lines.length > 0 && lines.every((at) => shown(of, at));

/** `path, lines 38-52`, cut before the numbers. */
export function splitLines(text: string): [string, string] | null {
  const m = /^(.*, lines? )([\d-]+)$/.exec(text);
  return m ? [m[1]!, m[2]!] : null;
}
