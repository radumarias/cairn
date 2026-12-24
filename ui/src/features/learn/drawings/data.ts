/**
 * What the drawings hold, kind by kind, as `docs/design/learn.md` describes it.
 * It comes from a trail file, which the server passes through: a part can be
 * missing or odd, and then `Drawing` says so instead of drawing.
 */
import type { Anchor } from "../../../lib/atlas/codebase";

/** A place, or `null` for one that is no longer in the code. */
export type Spot = Anchor | null;
/** Whose a value is: graphify's, Cairn's, or both had a hand in it. */
export type By = "first" | "second" | "both";

/** Who uses whom among the boxes of the big picture. */
export interface RingData {
  order: string[];
  first?: [string, string];
}

/** Calls, one after the other. */
export interface ChainLine {
  label: string;
  title: string;
  nodes: Spot[];
}
export interface ChainData {
  title?: string;
  text?: string;
  chains?: ChainLine[];
  nodes?: Spot[];
}

export interface SetsData {
  of: Anchor;
  others: Spot[];
}

export interface PlugData {
  traits: {
    of: Anchor;
    text: string;
    methods: { name: string; text: string; at: Spot }[];
    impls: { title: string; at: Anchor; fills: Spot[] }[];
    also?: string[];
    next?: { title: string; text: string; stop?: string };
  }[];
}

export interface PlayData {
  choice: string;
  count: string;
  actors: { id: string; title: string }[];
  steps: { id: string; from: string; to: string; returns?: boolean; message: string; text: string; at: Spot }[];
  ways: { id: string; title: string; heading: string; steps: string[]; counts: Record<string, number> }[];
}

export interface LifeData {
  title: string;
  text: string;
  start: string;
  states: LifeState[];
  moves: LifeMove[];
}
export interface LifeState {
  id: string;
  title: string;
  text: string;
  column: number;
  row: number;
}
export interface LifeMove {
  from: string;
  to: string;
  label: string;
  said: string;
  at?: Spot;
  fails?: boolean;
  /** Only until this state has been reached, or only after it. */
  before?: string;
  after?: string;
}

export interface GuardData {
  of: Anchor;
  by: Spot;
  title: string;
  fields: { name: string; skip?: boolean }[];
  added: string;
  says: { whole: string; broken: string; quiet: string; counts: string; ignored: string };
  forms: { whole: string; each: string };
  hush: string;
  ask: string;
  yes: string;
  no: string;
  error: string[];
}

export interface FieldsData {
  of: Anchor;
  first: { when: string; from: string; says: string };
  /** `{n}` in `says` stands for the number of fields that were empty before. */
  second: { when: string; from: string; says: string };
  fields: { name: string; text: string; from: By; at: Spot }[];
  /** For each field its value before and after. */
  samples: { title: string; name: string; values: [Value, Value][] }[];
}
export type Value = string | number | boolean | null;

/** `other`: graphify, `own`: Cairn, `later`: Cairn, when nobody waits for it any more. */
export type Runner = "other" | "own" | "later";
export interface Bar {
  id: string;
  title: string;
  text: string;
  who: Runner;
  at: Spot;
}
export interface Start {
  id: string;
  title: string;
  text: string;
  runs: number;
  /** For each bar the middle one, the lowest and the highest of the times, in milliseconds. */
  times: [number, number, number][];
}
export interface BarsData {
  /** Said where the waiting ends; `{t}` stands for the time. */
  done: string;
  who: Record<Runner, string>;
  bars: Bar[];
  starts: Start[];
}
export interface BarsStop {
  show: "where" | "whatif" | "twice";
  title: string;
  text?: string;
  /** The bar and the start to begin with. */
  first?: string;
  start?: string;
  /** What all of Cairn's own bars together are called. */
  own?: string;
  /** Two bars that do the same work, and what is said before and after one of them is left out. */
  drop?: string;
  keep?: string;
  before?: string;
  after?: string;
}

export interface DiskData {
  title: string;
  root: string;
  safe: string;
  files: {
    id: string;
    name: string;
    who: string;
    git: "yes" | "no" | "maybe";
    text: string;
    lose: string;
    optional?: boolean;
    holds?: { name: string; text: string }[];
    at: Spot;
  }[];
}

export interface TablesData {
  title: string;
  text: string;
  tables: Table[];
  acts: { title: string; text: string; table?: string; rows?: boolean; /** The kind of id that is no longer right. */ breaks?: string }[];
  note?: string;
}
export interface Table {
  name: string;
  text: string;
  at: Spot;
  columns: { name: string; text: string; key?: boolean; from?: string }[];
  rows: string[][];
}

export interface FormsData {
  of: Anchor;
  names: { id: string; title: string }[];
  who: Record<By, string>;
  source: { text: string; asks: { question: string; /** `{line}` stands for the number of `line`. */ answer: string; line?: Spot }[] };
  entry: { fields: [string, string | number][]; gaps: string[]; callers: number; calls: { name: string; confidence: string; score: number; at: Spot }[] };
  node: { fields: { name: string; value: Value; from: By }[]; callers: number };
  path: { title: string; steps: string[]; at: number; before?: number; question: { of: string; options: string[]; answer: number; at: Spot } };
  prompt: { size: number; rules: string[]; facts: { name: string; value: string; from: By }[] };
  answer: { sentences: Sentence[]; kept: number[]; swap: Spot; wrong: string; note?: string };
  row: { key: { name: string; title: string; text: string; value: string; other: string }[]; bytes: number };
  lesson: { edit: { at: Spot; text: string } };
}
export interface Sentence {
  text: string;
  lines: Spot[];
}
export interface FormsStop {
  show: string;
}
