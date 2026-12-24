/**
 * Where the reader is within the page: what the stage shows, the question being
 * answered, what is selected on the map. It lasts as long as the page, and stays
 * when a new graph makes the views load again.
 */
import type { Place } from "./codebase";
import type { FacetId, FacetValue } from "./links";
import { SvelteSet } from "svelte/reactivity";

export type StageView = "diagram" | "map" | "code";

/** A question while it is being answered. */
export interface Quiz {
  /** The stop. */
  id: string;
  /** The options chosen, by position. */
  chosen: number[];
  /** What was wrong at the last try: options, a line, a file or a part. */
  wrong: number[] | number | string | null;
  missed: number;
  done: boolean;
  /** The answer was shown, not found. */
  shown: boolean;
  /** Waiting for an answer on the stage. */
  picking: boolean;
}

export const blankQuiz = (id: string): Quiz => ({ id, chosen: [], wrong: null, missed: 0, done: false, shown: false, picking: false });

class Session {
  /** What the stage shows. `null`: what the stop wants. */
  stage = $state<StageView | null>(null);
  /** The place in the code that was asked for. `null`: the stop's own. */
  code = $state.raw<Place | null>(null);
  /** For each flow, the way it goes; the first when there is none. */
  way = $state<Record<string, string | undefined>>({});
  /** The step of a way that is not the first: it has no stops of its own. */
  wayStep = $state(0);
  /** The list of chapters is open, in a narrow window. */
  rail = $state(false);
  quiz = $state<Quiz | null>(null);
  /** The next stop opens at its question. */
  toQuestion = $state(false);
  /** The stop to go back to from the map. */
  back = $state<string | null>(null);

  #page = "";

  /**
   * Tells where the reader is. On another page the stage is as that page wants
   * it; a new graph opens the same page again and leaves everything in place.
   * `nearby`: still in the same chapter, where the way chosen for its flow goes on.
   */
  arrive(page: string, nearby = false): void {
    if (page === this.#page) return;
    this.#page = page;
    if (!nearby) this.way = {};
    this.resetStage();
    this.wayStep = 0;
    this.rail = false;
    if (this.quiz?.id !== page) this.quiz = null;
  }

  /** The stage as the stop wants it. */
  resetStage(): void {
    this.stage = null;
    this.code = null;
  }

  show(place: Place): void {
    this.code = place;
    this.stage = "code";
  }
}

export const session = new Session();

/** What is selected in Explore. */
export type Selection = { type: "file" | "symbol" | "layer"; i: number };
export type Colour = "category" | "level" | "age" | "read";

class Explore {
  selected = $state<Selection | null>(null);
  symbols = $state(false);
  colour = $state<Colour>("category");
  readonly hidden: Partial<Record<FacetId, SvelteSet<FacetValue>>> = $state({});
  code = $state.raw<Place | null>(null);
}

export const explore = new Explore();
