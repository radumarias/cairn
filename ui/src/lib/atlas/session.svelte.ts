/**
 * Where the reader is within the lessons: what the stage shows, and the question
 * being answered. It lasts as long as the page, and stays when a new graph makes
 * the views load again. The same for the map is in `explore.svelte.ts`.
 */
import { SvelteMap } from "svelte/reactivity";
import { Chat } from "../chat/chat.svelte";
import type { Place } from "./codebase";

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
  /** In a chapter, the way its flow goes; the first when there is none. It ends with the stop it was chosen at. */
  way = $state<Record<string, string | undefined>>({});
  /** The same for the flows in the view of their own. */
  flowWay = $state<Record<string, string | undefined>>({});
  /** The step of a way that is not the first: it has no stops of its own. */
  wayStep = $state(0);
  /** The list of chapters is open, in a narrow window. */
  rail = $state(false);
  quiz = $state<Quiz | null>(null);
  /** What is being written at the end of a chapter, by its id. None: what was kept. */
  readonly drafts = new SvelteMap<string, string>();
  /** The next stop opens at its question. */
  toQuestion = $state(false);
  /** The stop to go back to from the map. */
  back = $state<string | null>(null);

  #page = "";
  #talk: { stop: string; chat: Chat } | null = null;

  /** The conversation about a stop. It ends when the reader goes on to another one. */
  chatAbout(stop: string): Chat {
    if (this.#talk?.stop !== stop) {
      this.#talk?.chat.stop();
      this.#talk = { stop, chat: new Chat() };
    }
    return this.#talk.chat;
  }

  /**
   * Tells where the reader is. On another page the stage is as that page wants
   * it; a new graph opens the same page again and leaves everything in place.
   */
  arrive(page: string): void {
    if (page === this.#page) return;
    this.#page = page;
    this.way = {};
    this.resetStage();
    this.wayStep = 0;
    this.rail = false;
    if (this.quiz?.id !== page) this.quiz = null;
    this.#talk?.chat.stop();
    this.#talk = null;
  }

  /** The stage as the stop wants it. */
  resetStage(): void {
    this.stage = null;
    this.code = null;
  }

  /** Shows a place. The same one again brings its lines back into view. */
  show(place: Place): void {
    this.code = { ...place };
    this.stage = "code";
  }
}

export const session = new Session();
