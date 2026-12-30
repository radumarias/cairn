import { beforeEach, describe, expect, it } from "vitest";
import { progress } from "../../lib/atlas/progress.svelte";
import { session } from "../../lib/atlas/session.svelte";
import { sample } from "../../lib/atlas/testing";
import type { Stop } from "../../lib/atlas/codebase";
import { askAgain, check, choose, onStageResult, pickOnStage, placeNext, quizOf, reveal, shuffled, start } from "./quiz";
import { Way, contours } from "./terrain";
import { byFile, entryOf, isLocked, minutesOf, numberWord, partOfFile, stateOf, stopOfStep, wordsOf } from "./trail";
import { codeOf, diagramOf, firstView, middleOf, walkOf } from "./view";

const cb = sample();
const stop = (id: string) => cb.stops.get(id)!.stop;
const several: Stop = { ...stop("g-request-route"), id: "several" };
several.question = { ...several.question!, kind: "choose", options: ["a", "b", "c"], answers: [0, 2] };
const single: Stop = { ...several, id: "single", question: { ...several.question!, answers: [1] } };

beforeEach(() => {
  session.quiz = null;
  progress.forget();
});

describe("answering", () => {
  it("one right option: a click answers, a miss leaves it open", () => {
    choose(single, 0);
    expect(quizOf("single")).toMatchObject({ done: false, wrong: [0], missed: 1 });
    expect(progress.again("single")).toBe(true);
    choose(single, 1);
    expect(quizOf("single")).toMatchObject({ done: true, wrong: null });
    expect(progress.answers.get("single")).toEqual({ right: true, firstTry: false, tries: 2 });
    // It is over: another click changes nothing.
    choose(single, 0);
    expect(quizOf("single").done).toBe(true);
  });

  it("several right options: all of them, and no more", () => {
    for (const [picks, right] of [[[0], false], [[0, 1, 2], false], [[2, 0], true]] as const) {
      askAgain("several");
      picks.forEach((i) => choose(several, i));
      check(several, quizOf("several").chosen);
      expect(quizOf("several").done).toBe(right);
    }
    askAgain("several");
    choose(several, 1);
    choose(several, 1);
    expect(quizOf("several").chosen).toEqual([]);
    // After a miss the choice starts again.
    check(several, [1]);
    choose(several, 0);
    expect(quizOf("several").chosen).toEqual([0]);
  });

  it("steps in order: a wrong one is named and not placed", () => {
    const s = stop("start-line");
    placeNext(s, 1);
    expect(quizOf(s.id)).toMatchObject({ chosen: [], wrong: 1, missed: 1 });
    [0, 1, 2, 3].forEach((i) => placeNext(s, i));
    expect(quizOf(s.id)).toMatchObject({ chosen: [0, 1, 2, 3], done: true });
    expect(progress.answers.get(s.id)?.firstTry).toBe(false);
  });

  it("the steps are never shown in their order, and always in the same one", () => {
    for (let n = 2; n < 10; n++) {
      const order = shuffled(n);
      expect([...order].sort((a, b) => a - b)).toEqual(Array.from({ length: n }, (_, i) => i));
      expect(order).not.toEqual([...order].sort((a, b) => a - b));
      expect(shuffled(n)).toEqual(order);
    }
  });

  it("on the stage: waits there, says what was wrong, and shows the right one at the end", () => {
    const s = stop("start-store");
    expect(onStageResult(s)).toBeNull();
    start(s);
    expect(session.stage).toBe("map");
    expect(quizOf(s.id).picking).toBe(true);
    pickOnStage(s, "src/main.rs");
    expect(onStageResult(s)).toEqual({ right: null, wrong: "src/main.rs" });
    pickOnStage(s, s.question!.files[0]!);
    expect(onStageResult(s)).toEqual({ right: s.question!.files, wrong: null });
    expect(quizOf(s.id)).toMatchObject({ done: true, picking: false });
  });

  it("showing the answer counts as not known, once", () => {
    reveal(single);
    expect(quizOf("single")).toMatchObject({ done: true, shown: true });
    expect(progress.answers.get("single")).toMatchObject({ right: false, tries: 1 });
    askAgain("single");
    choose(single, 0);
    reveal(single);
    expect(progress.answers.get("single")?.tries).toBe(2);
  });
});

describe("chapters and stops", () => {
  const chapter = cb.chapter("start")!;

  it("counts what was read and goes on where the reader stopped", () => {
    expect(stateOf(chapter, new Set(["start-line", "elsewhere"]))).toEqual({ done: 1, total: 2 });
    expect(entryOf(chapter, new Set(["start-line"])).id).toBe("start-store");
    expect(entryOf(chapter, new Set(["start-line", "start-store"])).id).toBe("start-line");
    expect(minutesOf(chapter.stops)).toBe(2);
    expect(minutesOf([])).toBe(1);
    expect([numberWord(3), numberWord(12)]).toEqual(["Three", "12"]);
  });

  it("numbers a file by its first place", () => {
    const at = (file: string) => ({ file, span: null, node: null, note: null, confidence: null, score: null });
    expect(byFile([at("a"), at("b"), at("a"), at("c")]).map((p) => [p.anchor.file, p.n])).toEqual([["a", 1], ["b", 2], ["c", 4]]);
  });

  it("the longest beginning of a path decides which part a file is in", () => {
    const parts = [{ id: "all", paths: ["src/"] }, { id: "store", paths: ["src/store.rs", "tests/"] }];
    expect(partOfFile(parts, "src/store.rs")).toBe("store");
    expect(partOfFile(parts, "src/main.rs")).toBe("all");
    expect(partOfFile(parts, "README.md")).toBeUndefined();
  });

  it("takes the words that light up from the drawing of the chapter", () => {
    expect(wordsOf(cb, chapter, undefined)).toMatchObject({ client: ["a client", "the client"] });
    expect(Object.keys(wordsOf(cb, cb.chapter("parts")!, undefined))).toEqual(["serving", "storage"]);
    expect(Object.keys(wordsOf(cb, cb.chapter("answer")!, cb.flow("answer")))).toEqual(["client", "server", "store"]);
    expect(wordsOf(cb, cb.chapter("g-core")!, undefined)).toEqual({});
  });

  it("does not give away a file that has to be found", () => {
    const s = { ...stop("start-store"), parts: [] };
    expect(isLocked(s, false)).toBe(true);
    expect(isLocked(s, true)).toBe(false);
    expect(isLocked(stop("start-line"), false)).toBe(false);
  });
});

describe("the stage", () => {
  it("follows the way that is asked for", () => {
    const c = cb.chapter("answer")!;
    const flow = cb.flow("answer")!;
    expect(walkOf(cb, c, undefined)).toMatchObject({ way: flow.ways[0]!.id, other: false });
    expect(walkOf(cb, c, flow.ways[1]!.id)).toMatchObject({ way: flow.ways[1]!.id, other: true });
    expect(walkOf(cb, c, "gone")).toMatchObject({ other: false });
    expect(walkOf(cb, cb.chapter("start")!, undefined)).toBeNull();
    const step = stopOfStep(c, flow.steps[0]!);
    expect(step).toMatchObject({ id: "answer~parse", title: "The line is parsed", step: "parse" });
    expect(step.code).toHaveLength(1);
  });

  it("draws what there is, and falls back to the code for a drawing it does not know", () => {
    const kind = (c: string, s: string) => diagramOf(cb, cb.chapter(c)!, stop(s), walkOf(cb, cb.chapter(c)!, undefined));
    expect(kind("start", "start-line")).toBe("picture");
    expect(kind("answer", "answer-parse")).toBe("flow");
    expect(kind("parts", "parts-storage")).toBe("stack");
    expect(kind("g-core", "g-core-get")).toBe("near");
    const odd = { ...stop("start-line"), drawing: { kind: "hologram", data: {} } } as unknown as Stop;
    const c = cb.chapter("start")!;
    expect(diagramOf(cb, c, odd, null)).toBeNull();
    expect(firstView(c, odd, null)).toBe("code");
    expect(firstView(c, { ...odd, code: [], parts: [] }, null)).toBe("map");
  });

  it("starts with the view the stop asks for, when it can", () => {
    const c = cb.chapter("start")!;
    const s = stop("start-line");
    expect(firstView(c, s, "picture")).toBe("diagram");
    expect(firstView(c, { ...s, view: "code" }, "picture")).toBe("code");
    expect(firstView(c, { ...s, view: "code", code: [], parts: [] }, "picture")).toBe("map");
    expect(codeOf(s)).toMatchObject({ file: "src/server.rs" });
    expect(middleOf(cb, s)).toMatchObject({ file: { path: "src/server.rs" }, symbol: { name: "run" } });
    expect(middleOf(cb, { ...s, parts: [], code: [] })).toBeNull();
  });
});

describe("the hill", () => {
  it("draws lines of equal height, the same ones every time", () => {
    const lines = contours(700, 400);
    expect(lines.length).toBeGreaterThan(5);
    expect(lines.some((l) => l.major)).toBe(true);
    expect(lines.map((l) => l.d).join()).not.toContain("NaN");
    expect(contours(700, 400)).toEqual(lines);
  });

  it("leads from chapter to chapter up to the top", () => {
    const way = new Way(700, 400, 8);
    expect(way.marks).toHaveLength(8);
    const xs = way.marks.map((m) => way.at(m)[0]);
    expect(xs).toEqual([...xs].sort((a, b) => a - b));
    expect(way.marks.at(-1)).toBe(1);
    expect(new Way(700, 400, 1).marks).toEqual([1]);
  });

  it("is walked up to the first chapter that is not finished", () => {
    const way = new Way(700, 400, 3);
    const c = (done: number, total = 4) => ({ done, total });
    expect(way.walked([c(0), c(4), c(4)])).toBe(0);
    expect(way.walked([c(4), c(0), c(4)])).toBeCloseTo(way.marks[0]!);
    expect(way.walked([c(4), c(2), c(0)])).toBeCloseTo((way.marks[0]! + way.marks[1]!) / 2);
    expect(way.walked([c(4), c(4), c(4)])).toBeCloseTo(1);
  });
});
