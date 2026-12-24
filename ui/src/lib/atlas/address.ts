/**
 * Where the Learn, Explore and Flows views are, in the fragment:
 *
 *   #/learn                      the start page
 *   #/learn/<stop>               a stop
 *   #/learn/<chapter>/end        the end of a chapter
 *   #/learn/<route>/route        the end of a route, which can have the id of a chapter
 *   #/learn/<chapter>/page       a chapter on one page
 *   #/atlas                      the map
 *   #/flows/<flow>/<step>        a flow, at a step counted from 1
 */

export type Page =
  | { page: "home" }
  | { page: "stop"; id: string }
  | { page: "end"; id: string }
  | { page: "route"; id: string }
  | { page: "sheet"; id: string }
  | { page: "atlas" }
  | { page: "flows"; id: string | null; step: number };

export const LEARN = "learn";
export const ATLAS = "atlas";
export const FLOWS = "flows";

const decode = (s: string): string => {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
};

/** Reads a fragment. `null` for one of another view. */
export function parseAddress(hash: string): Page | null {
  const [head, a, b] = hash.replace(/^#?\/?/, "").split("?")[0]!.split("/").map(decode);
  if (head === ATLAS) return { page: "atlas" };
  if (head === FLOWS) {
    const step = Number(b);
    return { page: "flows", id: a || null, step: Number.isInteger(step) && step > 0 ? step - 1 : 0 };
  }
  if (head !== LEARN) return null;
  if (!a) return { page: "home" };
  if (b === "end") return { page: "end", id: a };
  if (b === "route") return { page: "route", id: a };
  if (b === "page") return { page: "sheet", id: a };
  return { page: "stop", id: a };
}

const part = encodeURIComponent;
export const homeHref = `#/${LEARN}`;
export const atlasHref = `#/${ATLAS}`;
export const stopHref = (id: string): string => `#/${LEARN}/${part(id)}`;
export const endHref = (chapter: string): string => `#/${LEARN}/${part(chapter)}/end`;
export const routeEndHref = (route: string): string => `#/${LEARN}/${part(route)}/route`;
export const sheetHref = (chapter: string): string => `#/${LEARN}/${part(chapter)}/page`;
/** `step` from 0. */
export const flowHref = (id?: string, step = 0): string => (id === undefined ? `#/${FLOWS}` : `#/${FLOWS}/${part(id)}/${step + 1}`);

export function go(href: string): void {
  if (location.hash !== href) location.hash = href;
}
