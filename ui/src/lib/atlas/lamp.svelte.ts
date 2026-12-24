/**
 * Words that light up a part of the drawing, and parts that light up their
 * words. Everything that stands for the same thing carries the same name in
 * `data-k`; one lamp at a time shines on all of them (`data-lit`), and a
 * drawing with something lit in it dims the rest (`data-lamp`).
 */

let over: string | null = null;
let held: string | null = null;

/** The file a lit name stands for, for the map, which is a canvas; and the name that is held. */
export const lamp = $state<{ file: number | null; held: string | null }>({ file: null, held: null });

const FILE = /^f(\d+)$/;
/** The name of a file's pin. */
export const fileKey = (i: number): string => `f${i}`;

/** Puts the light where it belongs. Views call it after they have drawn. */
export function paintLamp(): void {
  const keys = (over ?? held)?.split(" ") ?? [];
  const lit = keys.flatMap((k) => [...document.querySelectorAll(`[data-k~="${CSS.escape(k)}"]`)]);
  for (const e of document.querySelectorAll("[data-lit]")) if (!lit.includes(e)) e.removeAttribute("data-lit");
  for (const e of lit) e.setAttribute("data-lit", "");
  for (const d of document.querySelectorAll(".dia, .mapwrap")) d.toggleAttribute("data-lamp", lit.some((e) => d.contains(e)));
  const file = keys.map((k) => FILE.exec(k)?.[1]).find((n) => n !== undefined);
  lamp.file = file === undefined ? null : Number(file);
}

function shine(key: string | null): void {
  if (key === over) return;
  over = key;
  paintLamp();
}

/** Keeps the light on a part until it is chosen again, and brings the part into view. */
export function hold(key: string): void {
  held = held === key ? null : key;
  over = null;
  lamp.held = held;
  paintLamp();
  if (held) reveal();
}

/** Lets go of the part that is held: another one was chosen in the drawing. */
export function release(): void {
  held = lamp.held = null;
  paintLamp();
}

/** Scrolls the drawing to the part that is lit, if it is out of view. */
function reveal(): void {
  const part = document.querySelector(".dia .box[data-lit], .dia .crate[data-lit], .dia .actor[data-lit]");
  const view = part?.closest(".scroll, .dia");
  if (!part || !view) return;
  const a = part.getBoundingClientRect();
  const b = view.getBoundingClientRect();
  if (a.top >= b.top && a.bottom <= b.bottom && a.left >= b.left && a.right <= b.right) return;
  view.scrollBy({
    top: part.matches(".actor") ? 0 : (a.top + a.bottom - b.top - b.bottom) / 2,
    left: (a.left + a.right - b.left - b.right) / 2,
    behavior: "smooth",
  });
}

/** All dark, for a new lesson. */
export function dark(): void {
  over = held = null;
  lamp.held = null;
  paintLamp();
}

const named = (e: Event): string | null => (e.target instanceof Element ? (e.target.closest<HTMLElement>("[data-k]")?.dataset.k ?? null) : null);

/** The listeners of a view whose words and drawing light each other up. */
export const lampEvents = {
  onpointerover: (e: PointerEvent) => {
    if (e.pointerType === "mouse") shine(named(e));
  },
  onpointerleave: () => shine(null),
  onfocusin: (e: FocusEvent) => shine(e.target instanceof Element && e.target.matches(":focus-visible") ? named(e) : null),
  onfocusout: () => shine(null),
};
