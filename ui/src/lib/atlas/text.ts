/**
 * The text of the lessons: `code`, **strong** and {1} for a numbered place.
 * It is untrusted (a trail file comes with the repository), so it is cut into
 * pieces that the page prints as text, never as HTML.
 */

export type Piece =
  | { t: "text"; text: string }
  | { t: "code"; text: string }
  | { t: "strong"; text: string }
  /** The number of a place, with the full stop or comma that must stay on its line. */
  | { t: "pin"; n: number; tail: string }
  /** Words that name a part of the drawing. */
  | { t: "word"; key: string; pieces: Piece[] };

/** A text in which some words name a part of the drawing. */
export type Linked = { text: string; words: { from: number; to: number; key: string }[] };

// The server reads the same marks (`cairn_core::trail::Pins`), and `fixtures/trails/marks.json` holds the two together.
// The blanks before a number are taken from the first of them on: a trail file can hold a million in a row.
const MARK = /`([^`]+)`|\*\*([^*]+)\*\*|(?<!\s)\s*\{([1-9])\}/g;

function plain(text: string): Piece[] {
  const out: Piece[] = [];
  let last = 0;
  const push = (to: number) => {
    if (to > last) out.push({ t: "text", text: text.slice(last, to) });
  };
  for (const m of text.matchAll(MARK)) {
    // A stop or comma that a pin took with it can lie before the next mark.
    if (m.index > last) push(m.index);
    last = m.index + m[0].length;
    if (m[1] !== undefined) out.push({ t: "code", text: m[1] });
    // Of the marks in a strong text the numbers and the code count too.
    else if (m[2] !== undefined) out.push(...plain(m[2]).map((p): Piece => (p.t === "text" ? { t: "strong", text: p.text } : p)));
    else {
      const next = text[last] ?? "";
      const tail = /[.,:;!?)]/.test(next) ? next : "";
      last += tail.length;
      out.push({ t: "pin", n: Number(m[3]), tail });
    }
  }
  push(text.length);
  return out;
}

/** Cuts a text into the pieces the page prints. */
export function pieces(text: string | Linked): Piece[] {
  if (typeof text === "string") return plain(text);
  const out: Piece[] = [];
  let last = 0;
  for (const w of text.words) {
    out.push(...plain(text.text.slice(last, w.from)), { t: "word", key: w.key, pieces: plain(text.text.slice(w.from, w.to)) });
    last = w.to;
  }
  out.push(...plain(text.text.slice(last)));
  return out;
}

const escaped = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/**
 * Marks the words that name a part of the drawing, the first time each part is
 * named. `says`: the words of each part. The longest match wins, and nothing
 * inside `code` or **strong** is marked unless the words are the whole of it.
 */
export function linkWords(texts: string[], says: Record<string, string[]>): Linked[] {
  const all = Object.entries(says)
    .flatMap(([key, words]) => words.map((w) => [w, key] as const))
    .filter(([w]) => w.length > 0)
    .sort((a, b) => b[0].length - a[0].length);
  if (!all.length) return texts.map((text) => ({ text, words: [] }));
  const find = new RegExp(`(?<![\\w\`-])(?:${all.map(([w]) => escaped(w)).join("|")})(?![\\w\`]|-\\w)`, "gi");
  const keyOf = new Map(all.map(([w, key]) => [w.toLowerCase(), key]));
  const seen = new Set<string>();
  return texts.map((text) => {
    const marks = [...text.matchAll(MARK)]
      .filter((m) => m[3] === undefined)
      .map((m) => ({ from: m.index, to: m.index + m[0].length, strong: m[2] !== undefined }));
    const words: Linked["words"] = [];
    // Both go from left to right, so the marks that end before one match are done with.
    let next = 0;
    for (const m of text.matchAll(find)) {
      let from = m.index;
      let to = from + m[0].length;
      const key = keyOf.get(m[0].toLowerCase());
      if (key === undefined || seen.has(key)) continue;
      while (next < marks.length && marks[next]!.to <= from) next++;
      let k = next;
      const cuts = (x: (typeof marks)[number]) => (from > x.from && from < x.to) || (to > x.from && to < x.to);
      while (k < marks.length && marks[k]!.from < to && !cuts(marks[k]!)) k++;
      const inside = k < marks.length && marks[k]!.from < to ? marks[k] : undefined;
      if (inside) {
        // The marks go along with the words, or they would be cut in two.
        if (!inside.strong || from !== inside.from + 2 || to !== inside.to - 2) continue;
        ({ from, to } = inside);
      }
      seen.add(key);
      words.push({ from, to, key });
    }
    return { text, words };
  });
}

/** Without the numbers of places. In `code` they are none. */
export const unpinned = (text: string): string =>
  text.replace(MARK, (all, _code, strong, pin) => (strong !== undefined ? `**${unpinned(strong)}**` : pin !== undefined ? "" : all));
/** Without the marks: for a title attribute, a label, a comparison. */
export const bare = (text: string): string => unpinned(text).replace(/`|\*\*/g, "");

/** Whether a text has all the words that somebody typed, in any order. */
export function hasWords(typed: string): (text: string) => boolean {
  const words = typed.toLowerCase().split(/\s+/).filter(Boolean);
  return (text) => {
    const t = text.toLowerCase();
    return words.every((w) => t.includes(w));
  };
}
