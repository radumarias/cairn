/**
 * What the reader has read, answered and written. It is kept by the server in
 * the repository's `.cairn/cairn.db`, because the port, and with it the
 * browser's own storage, is another one at each start.
 */
import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { ApiError, get, post, type Schemas } from "../../api/client";

export type Depth = Schemas["TrailDepth"];
type Saved = Schemas["TrailProgress"];

export interface Answer {
  /** The latest answer was right. */
  right: boolean;
  firstTry: boolean;
  tries: number;
}
export interface Note {
  text: string;
  /** The points the reader ticked, by position. */
  points: number[];
}

const FIRST_DEPTH: Depth = "learn";

/** How long after the last change it is sent. */
const SAVE_AFTER_MS = 400;

export interface ProgressApi {
  load(): Promise<Saved>;
  save(p: Saved, last: boolean): Promise<unknown>;
}

const http: ProgressApi = {
  load: () => get("/api/trail/progress"),
  // `keepalive` lets the last change through while the page is being closed.
  save: (p, last) => post("/api/trail/progress", p, last ? { keepalive: true } : undefined),
};

export class Progress {
  readonly read = new SvelteSet<string>();
  readonly answers = new SvelteMap<string, Answer>();
  readonly notes = new SvelteMap<string, Note>();
  last = $state<string | null>(null);
  route = $state<string | null>(null);
  depth = $state<Depth>(FIRST_DEPTH);
  loaded = $state(false);
  /** Why the last change was not kept. The page goes on with it until it is closed. */
  error = $state<string | null>(null);

  #timer: ReturnType<typeof setTimeout> | undefined;
  /** How many times something was changed here, and how many saves are on their way. */
  #changes = 0;
  #sending = 0;
  /** The save that was begun last, which never fails, and whether it still waits for the one before. */
  #before: Promise<void> = Promise.resolve();
  #queued = false;
  #loading: Promise<void> | null = null;

  constructor(private readonly api: ProgressApi = http) {}

  /** Fetches what is kept, once for the page. */
  load(): Promise<void> {
    this.#loading ??= this.api.load().then(
      (p) => {
        const mine = this.#changes > 0 ? this.snapshot() : null;
        this.#take(p);
        this.loaded = true;
        if (!mine) return;
        this.#add(mine);
        this.#changed();
      },
      (e: unknown) => {
        // Without it the trail can still be walked. What is kept stays as it is: nothing is saved over it.
        this.error = `Your progress could not be read: ${message(e)}`;
        this.#loading = null;
      },
    );
    return this.#loading;
  }

  #take(p: Saved): void {
    this.read.clear();
    for (const id of p.read) this.read.add(id);
    this.answers.clear();
    for (const a of p.answers) this.answers.set(a.stop, { right: a.right, firstTry: a.first_try, tries: a.tries });
    this.notes.clear();
    for (const n of p.notes) this.notes.set(n.chapter, { text: n.text, points: [...n.points] });
    this.last = p.last;
    this.route = p.route;
    this.depth = p.depth;
  }

  /** Adds what was done here before the rest was there. */
  #add(mine: Saved): void {
    for (const id of mine.read) this.read.add(id);
    for (const a of mine.answers) {
      const had = this.answers.get(a.stop);
      this.answers.set(a.stop, { right: a.right, firstTry: had ? had.firstTry : a.first_try, tries: a.tries + (had?.tries ?? 0) });
    }
    for (const n of mine.notes) this.notes.set(n.chapter, { text: n.text || (this.notes.get(n.chapter)?.text ?? ""), points: [...n.points] });
    this.last = mine.last ?? this.last;
    this.route = mine.route ?? this.route;
    if (mine.depth !== FIRST_DEPTH) this.depth = mine.depth;
  }

  /**
   * Takes over what another tab saved since. A save sends all there is, so a tab
   * that has not looked would undo it.
   */
  async refresh(): Promise<void> {
    // What is not saved yet, or could not be, is only here.
    const waiting = () => this.#timer !== undefined || this.#sending > 0 || this.error !== null;
    if (!this.loaded || waiting()) return;
    const before = this.#changes;
    const p = await this.api.load().catch(() => null);
    if (p && before === this.#changes && !waiting()) this.#take(p);
  }

  snapshot(): Saved {
    return {
      read: [...this.read],
      answers: [...this.answers].map(([stop, a]) => ({ stop, right: a.right, first_try: a.firstTry, tries: a.tries })),
      notes: [...this.notes].map(([chapter, n]) => ({ chapter, text: n.text, points: [...n.points] })),
      last: this.last,
      route: this.route,
      depth: this.depth,
    };
  }

  #changed(): void {
    this.#changes++;
    if (!this.loaded) return;
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.flush(), SAVE_AFTER_MS);
  }

  /**
   * Sends what is waiting to be sent. `last`: the page is about to go away.
   * A save has all there is and takes the place of the one before, so two on
   * their way at once could end with the older one. Only `last` cannot wait.
   */
  async flush(last = false): Promise<void> {
    if (this.#timer === undefined && !(last && this.#queued)) return;
    clearTimeout(this.#timer);
    this.#timer = undefined;
    // The one that waits takes along what has changed since.
    if (this.#queued && !last) return this.#before;
    this.#sending++;
    return (this.#before = this.#send(this.#before, last));
  }

  async #send(before: Promise<void>, last: boolean): Promise<void> {
    if (!last) {
      this.#queued = true;
      await before;
      this.#queued = false;
    }
    try {
      await this.api.save(this.snapshot(), last);
      this.error = null;
    } catch (e) {
      this.error = `Your progress could not all be saved: ${message(e)}`;
    } finally {
      this.#sending--;
    }
  }

  /** Reads or saves once more, after an error. */
  async retry(): Promise<void> {
    this.error = null;
    if (!this.loaded) return this.load();
    this.#changed();
    await this.flush();
  }

  markRead(id: string): void {
    if (this.read.has(id)) return;
    this.read.add(id);
    this.#changed();
  }

  answered(id: string, right: boolean): void {
    const had = this.answers.get(id);
    this.answers.set(id, { right, firstTry: had ? had.firstTry : right, tries: (had?.tries ?? 0) + 1 });
    this.read.add(id);
    this.#changed();
  }

  /** Missed, and not yet put right on a later try. */
  again(id: string): boolean {
    return this.answers.get(id)?.right === false;
  }

  setLast(id: string): void {
    if (this.last === id) return;
    this.last = id;
    this.#changed();
  }

  setRoute(id: string | null): void {
    this.route = id;
    this.#changed();
  }

  setDepth(depth: Depth): void {
    this.depth = depth;
    this.#changed();
  }

  setNote(chapter: string, text: string): void {
    if (text) this.notes.set(chapter, { text, points: this.notes.get(chapter)?.points ?? [] });
    else this.notes.delete(chapter);
    this.#changed();
  }

  setPoints(chapter: string, points: number[]): void {
    this.notes.set(chapter, { text: this.notes.get(chapter)?.text ?? "", points });
    this.#changed();
  }

  /** Forgets what was read, answered and written. The route and the depth are settings and stay. */
  forget(): void {
    this.read.clear();
    this.answers.clear();
    this.notes.clear();
    this.last = null;
    this.#changed();
  }
}

const message = (e: unknown): string => (e instanceof ApiError || e instanceof Error ? e.message : "the server did not answer");

export const progress = new Progress();
if (typeof addEventListener === "function") {
  addEventListener("pagehide", () => void progress.flush(true));
  // From one tab to another: this one saves, and the other one looks what is new.
  addEventListener("blur", () => void progress.flush());
  addEventListener("focus", () => void progress.refresh());
}
