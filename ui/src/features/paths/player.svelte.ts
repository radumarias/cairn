import { httpPathsApi, type CheckpointResult, type Node, type Path, type PathView, type PathsApi, type ProgressState, type SourceSlice, type Step } from "./api";

export const message = (e: unknown) => (e instanceof Error ? e.message : "Something went wrong");

const DONE: ProgressState[] = ["read", "passed", "failed"];

/** The minutes a path takes, in words. */
export function minutesLabel(minutes: number): string {
  return minutes < 1 ? "under a minute" : `about ${minutes} min`;
}

export function totalMinutes(path: Pick<Path, "steps">): number {
  return path.steps.reduce((sum, s) => sum + s.minutes, 0);
}

/**
 * A step that is only the lead's note: no code of its own, no focus nodes, a note.
 * With no note (every target missing) it keeps the lesson area and its fallback text.
 */
export const noteOnly = (step: Pick<Step, "source" | "focus" | "note">): boolean => !step.source && step.focus.length === 0 && !!step.note;

/** The problems of a path, none for a document without the field. */
export const problemsOf = (path: Pick<Path, "problems">) => path.problems ?? [];

/** The problems of a plan that are about the plan as a whole. */
export const planWide = (path: Pick<Path, "problems" | "steps">) => problemsOf(path).filter((p) => p.step == null || !path.steps.some((s) => s.id === p.step));

/** The problems of one step. */
export const stepProblems = (path: Pick<Path, "problems">, step: string) => problemsOf(path).filter((p) => p.step === step);

/**
 * Where to resume: the first step with no record, or one gone stale. A path
 * that was read to the end opens at its first step.
 */
export function resumeIndex(path: Pick<Path, "steps">, progress: Record<string, ProgressState>): number {
  const i = path.steps.findIndex((s) => !DONE.includes(progress[s.id] as ProgressState));
  return i < 0 ? 0 : i;
}

const storeKey = (id: string) => `cairn.path.${id}`;

function isPathView(v: unknown): v is PathView {
  return !!v && typeof v === "object" && "path" in v && Array.isArray((v as PathView).path?.steps);
}
function isPath(v: unknown): v is Path {
  return !!v && typeof v === "object" && Array.isArray((v as Path).steps) && typeof (v as Path).id === "string";
}

/**
 * Paths the server does not serve by id or record progress for: the change-prep
 * reading list (`change/<node id>`, built by `GET /api/change`) and `task:<node id>`.
 * The page that links to one hands it over, so the player neither asks
 * `GET /api/path` for it first nor posts progress for its steps.
 */
export const isHandedId = (id: string): boolean => id.startsWith("change/") || id.startsWith("task:");

/**
 * A path the server cannot build, handed over by the page that links to it: in
 * `history.state.cairnPath`, or in sessionStorage under `cairn.path.<id>`.
 * Either holds a `Path` or a `PathView`.
 */
export function handedPath(id: string): PathView | Path | null {
  const candidates: unknown[] = [(history.state as { cairnPath?: unknown } | null)?.cairnPath];
  try {
    const raw = sessionStorage.getItem(storeKey(id));
    if (raw) candidates.push(JSON.parse(raw));
  } catch {
    /* no storage, or not JSON: the server is asked instead */
  }
  for (const c of candidates) {
    if (isPathView(c) && c.path.id === id) return c;
    if (isPath(c) && c.id === id) return c;
  }
  return null;
}

/** The player: the open path, the step shown, and what the learner did in it. */
export class Player {
  view = $state.raw<PathView | null>(null);
  index = $state(0);
  error = $state<string | null>(null);
  loading = $state(false);
  progress = $state<Record<string, ProgressState>>({});
  /** Steps that were stale when the path opened; they stay marked for this visit, though opening one records it read. */
  stale = $state<Record<string, boolean>>({});
  answers = $state.raw<Record<string, string[]>>({});
  results = $state.raw<Record<string, CheckpointResult>>({});
  answering = $state(false);
  source = $state.raw<SourceSlice | null>(null);
  sourceError = $state<string | null>(null);
  /** Called when the step shown changes, so the URL can follow. */
  onstep: (id: string, index: number) => void = () => {};

  /** The path being opened, until it has loaded. */
  opening = $state<string | null>(null);

  #api: PathsApi;
  #token = 0;
  #srcToken = 0;

  constructor(api: PathsApi = httpPathsApi) {
    this.#api = api;
  }

  get path() { return this.view?.path ?? null; }
  get step(): Step | null { return this.path?.steps[this.index] ?? null; }
  get nodes(): Record<string, Node> { return Object.fromEntries((this.view?.nodes ?? []).map((n) => [n.id, n] as const)); }
  get checkpoint() { return this.step?.checkpoint ?? null; }
  get chosen(): string[] { return this.step ? (this.answers[this.step.id] ?? []) : []; }
  get result(): CheckpointResult | null { return this.step ? (this.results[this.step.id] ?? null) : null; }
  get done() { return this.path ? this.path.steps.filter((s) => DONE.includes(this.progress[s.id] as ProgressState)).length : 0; }
  get minutesLeft() { return this.path ? this.path.steps.slice(this.index).reduce((n, s) => n + s.minutes, 0) : 0; }
  label = (id: string) => this.nodes[id]?.label ?? id;

  /** Open a path at step `at`, or where the learner stopped when `at` is null. */
  async open(id: string, at: number | null): Promise<void> {
    const token = ++this.#token;
    this.loading = true;
    this.opening = id;
    this.error = null;
    try {
      const [view, rows] = await Promise.all([this.#load(id), this.#api.progress().catch(() => [])]);
      if (token !== this.#token) return;
      this.progress = Object.fromEntries(rows.map((r) => [r.step, r.state]));
      this.stale = Object.fromEntries(rows.filter((r) => r.state === "stale").map((r) => [r.step, true]));
      this.answers = {};
      this.results = {};
      this.view = view;
      const last = view.path.steps.length - 1;
      await this.goto(Math.max(0, Math.min(at ?? resumeIndex(view.path, this.progress), last)));
    } catch (e) {
      if (token === this.#token) {
        this.view = null;
        this.error = message(e);
      }
    } finally {
      if (token === this.#token) {
        this.loading = false;
        this.opening = null;
      }
    }
  }

  async #load(id: string): Promise<PathView> {
    const handed = isHandedId(id) ? handedPath(id) : null;
    let found = handed;
    if (!found) {
      try {
        return await this.#api.path(id);
      } catch (e) {
        found = handedPath(id);
        if (!found) throw e;
      }
    }
    if (isPathView(found)) return found;
    // A bare path: the nodes its steps name are read one by one; one that fails keeps its id as its label.
    const ids = found.steps
      .flatMap((s) => [...s.focus, ...(s.checkpoint ? [s.checkpoint.subject, ...s.checkpoint.choices, ...s.checkpoint.expected, ...s.checkpoint.edges.flatMap((e) => [e.source, e.target])] : [])])
      .filter((n, i, all) => all.indexOf(n) === i);
    const nodes = (await Promise.all(ids.map((n) => this.#api.node(n).catch(() => null)))).filter((n): n is Node => n !== null);
    return { path: found, nodes };
  }

  /** Show step `i`: record it as read and load its code. */
  async goto(i: number): Promise<void> {
    const steps = this.path?.steps;
    if (!steps || i < 0 || i >= steps.length) return;
    this.index = i;
    this.error = null;
    const step = steps[i]!;
    this.onstep(this.path!.id, i);
    void this.#loadSource(step);
    const token = this.#token;
    const was = this.progress[step.id];
    // A step already passed or failed keeps its record; reading it again adds nothing.
    if (was === "passed" || was === "failed") return;
    // The server does not know the steps of a handed path: nothing to record.
    if (isHandedId(this.path!.id)) return;
    try {
      const p = await this.#api.markRead(step.id);
      // An answer that came back first is not overwritten by the read.
      const now = this.progress[step.id];
      if (token === this.#token && now !== "passed" && now !== "failed") this.progress = { ...this.progress, [step.id]: p.state };
    } catch {
      /* progress is a convenience; the path goes on */
    }
  }

  next() { return this.goto(this.index + 1); }
  prev() { return this.goto(this.index - 1); }

  /** The file and lines a step shows: its own source, else its first node's. */
  place(step: Step): { file: string; start: number; end: number } | null {
    const at = step.source ?? this.nodes[step.focus[0] ?? ""] ?? null;
    if (!at?.file) return null;
    const span = "span" in at ? at.span : null;
    return span ? { file: at.file, start: span.start, end: span.end } : null;
  }

  async #loadSource(step: Step) {
    const token = ++this.#srcToken;
    this.source = null;
    this.sourceError = null;
    const at = this.place(step);
    if (!at) return;
    try {
      const s = await this.#api.source(at.file, Math.max(1, at.start - 2), at.end + 2);
      if (token === this.#srcToken) this.source = s;
    } catch (e) {
      if (token === this.#srcToken) this.sourceError = message(e);
    }
  }

  /** Pick (or un-pick) choice `n`, 0-based. A single-answer question holds one pick. */
  choose(n: number) {
    const step = this.step;
    const cp = this.checkpoint;
    const id = cp?.choices[n];
    if (!step || !cp || id === undefined || this.result) return;
    const cur = this.chosen;
    const next = cp.expected.length === 1 ? [id] : cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id];
    this.answers = { ...this.answers, [step.id]: next };
  }

  retry() {
    const step = this.step;
    if (!step) return;
    this.results = Object.fromEntries(Object.entries(this.results).filter(([k]) => k !== step.id));
    this.answers = { ...this.answers, [step.id]: [] };
  }

  async submit(): Promise<void> {
    const step = this.step;
    const chosen = this.chosen;
    if (!step || !chosen.length || this.answering || this.result) return;
    this.answering = true;
    this.error = null;
    try {
      const r = await this.#api.answer(step.id, chosen);
      this.results = { ...this.results, [step.id]: r };
      this.progress = { ...this.progress, [step.id]: r.correct ? "passed" : "failed" };
      this.stale = { ...this.stale, [step.id]: false };
    } catch (e) {
      this.error = message(e);
    } finally {
      this.answering = false;
    }
  }

  close() {
    this.#token++;
    this.#srcToken++;
    this.loading = false;
    this.opening = null;
    this.view = null;
  }
}
