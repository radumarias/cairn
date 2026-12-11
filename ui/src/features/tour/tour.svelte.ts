import { addCanvasOverlay, canvasHooks, focusCanvas } from "../canvas/hooks.svelte";
import type { Workspace } from "../../lib/workspace";
import type { Checkpoint, CheckpointResult, Edge, Narration, Node, PathList, PathView, ProgressState, Step, TourApi } from "./api";
import { httpTourApi } from "./api";

/** The edge that leads into a step of a follow-a-request path, or null when the graph does not show one. */
export interface Hop {
  edge: Edge;
}

export const message = (e: unknown) => (e instanceof Error ? e.message : "Something went wrong");

/** How an edge was found, in words: `extracted`, or `inferred 0.85` (the weak ones are labelled). */
export function confidenceLabel(e: Pick<Edge, "confidence" | "score">): string {
  const c = e.confidence.toLowerCase();
  return e.confidence === "EXTRACTED" || e.score === null ? c : `${c} ${e.score.toFixed(2)}`;
}

/** The weaker the confidence, the lower the rank; used to find the weakest hop. */
export function strength(e: Pick<Edge, "confidence" | "score">): number {
  // The tier first, then the score (a missing one counts as 0), as the trace view ranks a path.
  const tier = e.confidence === "EXTRACTED" ? 2 : e.confidence === "INFERRED" ? 1 : 0;
  return tier * 2 + (e.score ?? 0);
}

/** The question a checkpoint asks, in words. */
export function question(c: Checkpoint, label: string): string {
  switch (c.template) {
    case "who_calls": return `Which of these calls ${label}?`;
    case "implements": return `What does ${label} implement?`;
    case "defined_in": return `Which file defines ${label}?`;
    case "affected_by_change": return `Which of these is affected if ${label} changes?`;
  }
}

/** A step that is only the lead's note: no code of its own, no focus nodes, a note. It has no narration and moves nothing. */
export const noteOnly = (step: Pick<Step, "source" | "focus" | "note">): boolean => !step.source && step.focus.length === 0 && !!step.note;

/** The tour player: the list of paths, the path being walked, and what the learner did in it. */
export class Tour {
  list = $state.raw<PathList | null>(null);
  listError = $state<string | null>(null);
  view = $state.raw<PathView | null>(null);
  index = $state(0);
  error = $state<string | null>(null);
  progress = $state<Record<string, ProgressState>>({});
  /** Steps whose code changed after they were read, as the path was opened. */
  stale = $state<Record<string, boolean>>({});
  /** The edge into each step (follow-a-request only), by step index. */
  hops = $state.raw<Record<number, Edge>>({});
  narration = $state.raw<Narration | null>(null);
  /** The narration was written for older code. */
  narrationStale = $state(false);
  answers = $state.raw<Record<string, string[]>>({});
  results = $state.raw<Record<string, CheckpointResult>>({});
  answering = $state(false);

  #ws: Workspace;
  #api: TourApi;
  #token = 0;
  #stop: (() => void) | null = null;

  constructor(ws: Workspace, api: TourApi = httpTourApi) {
    this.#ws = ws;
    this.#api = api;
  }

  get path() { return this.view?.path ?? null; }
  get step() { return this.path?.steps[this.index] ?? null; }
  get nodes(): Record<string, Node> { return Object.fromEntries((this.view?.nodes ?? []).map((n) => [n.id, n] as const)); }
  get done() { return this.path ? this.path.steps.filter((s) => this.progress[s.id] && this.progress[s.id] !== "stale").length : 0; }

  /** The id of the step-to-step hop that is weakest, among those the graph shows. */
  get weakest(): number | null {
    let at: number | null = null;
    let low = Infinity;
    for (const [i, e] of Object.entries(this.hops)) {
      const s = strength(e);
      if (s < low) { low = s; at = Number(i); }
    }
    // Only worth marking when something is not extracted.
    return at !== null && this.hops[at]!.confidence !== "EXTRACTED" ? at : null;
  }

  async load(): Promise<void> {
    this.listError = null;
    try {
      const [list, report] = await Promise.all([this.#api.paths(), this.#api.progress().catch(() => null)]);
      this.list = list;
      if (report) this.#readProgress(report.progress);
    } catch (e) {
      this.listError = message(e);
    }
  }

  #readProgress(rows: readonly { step: string; state: ProgressState }[]) {
    this.progress = Object.fromEntries(rows.map((r) => [r.step, r.state]));
    this.stale = Object.fromEntries(rows.filter((r) => r.state === "stale").map((r) => [r.step, true]));
  }

  async start(id: string, at = 0): Promise<void> {
    const token = ++this.#token;
    this.error = null;
    try {
      const [view, report] = await Promise.all([this.#api.path(id), this.#api.progress().catch(() => null)]);
      if (token !== this.#token) return;
      if (report) this.#readProgress(report.progress);
      this.view = view;
      this.hops = {};
      this.answers = {};
      this.results = {};
      this.#attach();
      void this.#loadHops(view, token);
      await this.goto(Math.min(at, view.path.steps.length - 1));
    } catch (e) {
      if (token === this.#token) this.error = message(e);
    }
  }

  #attach() {
    this.#stop?.();
    this.#stop = addCanvasOverlay({
      id: "tour",
      card: (card) => {
        const step = this.step;
        if (!step || !card.node || !step.focus.includes(card.node)) return null;
        return { tone: "accent", badge: `step ${this.index + 1}` };
      },
    });
  }

  /** The Tour tab was left: the canvas goes back to normal; the step is kept. */
  suspend() {
    this.#stop?.();
    this.#stop = null;
    if (this.view) focusCanvas(null);
  }

  /** The Tour tab is shown again: ring the step's cards once more. */
  resume() {
    if (!this.view) return;
    this.#attach();
    focusCanvas(this.step?.focus ?? null);
  }

  /**
   * The graph changed while a path was open: read the path and progress again.
   * A step that went stale stays marked for this visit.
   */
  async refresh(): Promise<void> {
    const id = this.path?.id;
    if (!id) return;
    const token = this.#token;
    try {
      const [view, report] = await Promise.all([this.#api.path(id), this.#api.progress()]);
      if (token !== this.#token) return;
      const before = this.stale;
      this.#readProgress(report.progress);
      this.stale = { ...before, ...this.stale };
      this.view = view;
      this.index = Math.min(this.index, view.path.steps.length - 1);
      this.answers = {};
      this.results = {};
      if (this.step) focusCanvas(noteOnly(this.step) ? null : this.step.focus);
    } catch {
      /* the next change tries again; the open step stays readable */
    }
  }

  async #loadHops(view: PathView, token: number) {
    if (view.path.kind !== "follow_request") return;
    const steps = view.path.steps;
    const found: Record<number, Edge> = {};
    await Promise.all(
      steps.map(async (s, i) => {
        const from = steps[i - 1]?.focus ?? [];
        if (!from.length || !s.focus.length) return;
        try {
          // Any node of the previous step may be the one that makes the call.
          const rs = await Promise.all(from.map((id) => this.#api.callsFrom(id)));
          const e = rs
            .flatMap((r) => r.edges)
            .filter((x) => x.relation === "calls" && from.includes(x.source) && s.focus.includes(x.target))
            .sort((a, b) => strength(b) - strength(a))[0];
          if (e) found[i] = e;
        } catch {
          /* a hop with no edge is simply not labelled */
        }
      }),
    );
    if (token === this.#token) this.hops = found;
  }

  /** Go to step `i`: record it as read, move the canvas to its nodes, open the first in Info. */
  async goto(i: number): Promise<void> {
    const steps = this.path?.steps;
    if (!steps || i < 0 || i >= steps.length) return;
    this.index = i;
    const step = steps[i]!;
    this.narration = null;
    this.narrationStale = false;
    this.error = null;
    const first = step.focus[0];
    if (first) {
      this.#ws.select(first);
      this.#ws.setTab("tour");
    }
    // A note-only step moves nothing; it only lets go of the rings of the step before.
    const bare = noteOnly(step);
    if (!bare || canvasHooks.focus) focusCanvas(bare ? null : step.focus);
    const token = this.#token;
    const was = this.progress[step.id];
    // A step already passed or failed keeps its record; reading it again adds nothing.
    if (was !== "passed" && was !== "failed") {
      try {
        const p = await this.#api.markRead(step.id);
        if (token === this.#token) this.progress = { ...this.progress, [step.id]: p.state };
      } catch {
        /* progress is a convenience; the tour goes on */
      }
    }
    if (noteOnly(step)) return;
    const n = await this.#api.narration(step.slot);
    if (token === this.#token && this.step?.id === step.id) {
      this.narration = n.narration;
      this.narrationStale = n.stale;
    }
  }

  next() { return this.goto(this.index + 1); }
  prev() { return this.goto(this.index - 1); }

  close() {
    this.#token++;
    this.#stop?.();
    this.#stop = null;
    focusCanvas(null);
    this.view = null;
    this.index = 0;
    this.error = null;
  }

  choose(step: string, ids: string[]) {
    this.answers = { ...this.answers, [step]: ids };
    if (this.results[step]) {
      this.results = Object.fromEntries(Object.entries(this.results).filter(([k]) => k !== step));
    }
  }

  async answer(step: string): Promise<void> {
    const chosen = this.answers[step] ?? [];
    if (!chosen.length || this.answering) return;
    this.answering = true;
    this.error = null;
    try {
      const r = await this.#api.answer(step, chosen);
      this.results = { ...this.results, [step]: r };
      this.progress = { ...this.progress, [step]: r.correct ? "passed" : "failed" };
    } catch (e) {
      this.error = message(e);
    } finally {
      this.answering = false;
    }
  }
}
