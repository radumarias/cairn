/** Small words that several drawings share. */

const WORDS = "no one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty".split(" ");
/** A number as it is written in a sentence: "four", and digits past twenty. */
export const inWords = (n: number): string => WORDS[n] ?? String(n);

export const upper = (s: string): string => s.slice(0, 1).toUpperCase() + s.slice(1);

/** The middle of a long name left out. */
export const shorter = (s: string, most: number, head: number, tail: number): string => (s.length > most ? `${s.slice(0, head)}…${s.slice(-tail)}` : s);

/** The start of a long text, up to a whole word. */
export const opening = (s: string, most: number): string => `${s.slice(0, most).replace(/\s+\S*$/, "")} …`;
