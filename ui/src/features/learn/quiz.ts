/**
 * Answering the question of a stop. A first miss gives a hint and another try,
 * never the answer. Every try goes into the reader's progress.
 */
import type { Schemas } from "../../api/client";
import { go, stopHref } from "../../lib/atlas/address";
import type { Stop } from "../../lib/atlas/codebase";
import { progress } from "../../lib/atlas/progress.svelte";
import { blankQuiz, session, type Quiz, type StageView } from "../../lib/atlas/session.svelte";

type Question = Schemas["StopQuestion"];
type OnStage = "line" | "file" | "part";

/** Where the answers are given that are not given in the text, and what that place is called. */
export const STAGE: Record<OnStage, { view: StageView; where: string }> = {
  line: { view: "code", where: "in the code" },
  file: { view: "map", where: "on the map" },
  part: { view: "diagram", where: "in the drawing" },
};
export const placeFor = (q: Question | null | undefined) => (q && Object.hasOwn(STAGE, q.kind) ? STAGE[q.kind as OnStage] : null);

export const quizOf = (stop: string): Quiz => (session.quiz?.id === stop ? session.quiz : blankQuiz(stop));

function put(stop: string, part: Partial<Quiz>): void {
  session.quiz = { ...quizOf(stop), ...part };
}

const rightOnStage = (q: Question): readonly (number | string)[] => (q.kind === "line" ? q.lines : q.kind === "file" ? q.files : q.parts);

/** The question is over: the code shows the right line, and not the place that was asked for before. */
function toAnswer(q: Question): void {
  if (q.kind === "line") session.code = null;
}

/** An answer given on the stage: a line, a file or a part of the drawing. */
export function pickOnStage(stop: Stop, value: number | string): void {
  const q = stop.question;
  const z = quizOf(stop.id);
  if (!q || z.done) return;
  const right = rightOnStage(q).includes(value);
  progress.answered(stop.id, right);
  if (right) toAnswer(q);
  put(stop.id, right ? { done: true, wrong: null, picking: false } : { wrong: value, missed: z.missed + 1 });
}

/** The options of `choose`, by position. With several right ones, all of them and no more. */
export function check(stop: Stop, chosen: number[]): void {
  const q = stop.question;
  const z = quizOf(stop.id);
  if (!q || z.done) return;
  const right = chosen.length === q.answers.length && chosen.every((i) => q.answers.includes(i));
  progress.answered(stop.id, right);
  put(stop.id, { chosen, done: right, missed: z.missed + (right ? 0 : 1), wrong: right ? null : chosen });
}

/** Ticks an option, or answers with it when a single one is right. */
export function choose(stop: Stop, i: number): void {
  const q = stop.question;
  const z = quizOf(stop.id);
  if (!q || z.done) return;
  if (q.answers.length === 1) return check(stop, [i]);
  // After a miss the choice starts again.
  const now = z.wrong === null ? z.chosen : [];
  put(stop.id, { wrong: null, chosen: now.includes(i) ? now.filter((x) => x !== i) : [...now, i] });
}

/** The next one in the right order. */
export function placeNext(stop: Stop, i: number): void {
  const q = stop.question;
  const z = quizOf(stop.id);
  if (!q || z.done || z.chosen.includes(i)) return;
  if (i !== z.chosen.length) {
    progress.answered(stop.id, false);
    put(stop.id, { missed: z.missed + 1, wrong: i });
    return;
  }
  const chosen = [...z.chosen, i];
  const done = chosen.length === q.options.length;
  if (done) progress.answered(stop.id, z.missed === 0);
  put(stop.id, { chosen, done, wrong: null });
}

/** The options of `order` in the order they are shown: always the same for a question, and never the right one. */
export function shuffled(n: number): number[] {
  const key = (i: number) => ((i * 7 + 3) * (n + 5)) % 11;
  const out = Array.from({ length: n }, (_, i) => i).sort((a, b) => key(a) - key(b) || b - a);
  return out.every((x, i) => x === i) ? out.reverse() : out;
}

export function reveal(stop: Stop): void {
  if (!quizOf(stop.id).missed) progress.answered(stop.id, false);
  if (stop.question) toAnswer(stop.question);
  put(stop.id, { done: true, shown: true, wrong: null, picking: false });
}

export function askAgain(stop: string): void {
  session.quiz = blankQuiz(stop);
}

/** Opens a stop at its question, to try it once more. The overview has no questions. */
export function seeAgain(stop: string): void {
  askAgain(stop);
  if (progress.depth === "overview") progress.setDepth("learn");
  session.toQuestion = true;
  go(stopHref(stop));
}

/** Waits for the answer on the stage. */
export function start(stop: Stop): void {
  const place = placeFor(stop.question);
  if (!place) return;
  session.quiz = { ...blankQuiz(stop.id), picking: true };
  session.stage = place.view;
}

/** What the stage shows of an answer: the right ones once it is over, the wrong one after a miss. */
export function onStageResult(stop: Stop): { right: readonly (number | string)[] | null; wrong: number | string | null } | null {
  const z = quizOf(stop.id);
  if (!stop.question || !placeFor(stop.question)) return null;
  if (z.done) return { right: rightOnStage(stop.question), wrong: null };
  return z.wrong === null || Array.isArray(z.wrong) ? null : { right: null, wrong: z.wrong };
}
