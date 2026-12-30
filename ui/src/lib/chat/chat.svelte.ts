import { post, type Schemas } from "../../api/client";
import { nodeAt } from "../narration";

export type Answer = Schemas["Answer"];

/** Turns sent along with a question; the server reads no more. */
export const HISTORY_TURNS = 6;

/** One question and what came back. All three empty: the reply is on its way. */
export interface Turn {
  question: string;
  answer: Answer | null;
  error: string | null;
  stopped: boolean;
}

/** What the reader has open: the nodes, and a title in words. */
export interface Open {
  about?: string[];
  reading?: string | null;
}

/** The text of a reply, without its citations. */
export const replyText = (r: Schemas["Reply"]): string => r.paragraphs.map((p) => p.sentences.map((s) => s.text).join(" ")).join(" ");

/** The nodes whose lines the reply cites, each once. */
function citedNodes({ reply, subgraph }: Answer): string[] {
  const at = reply.paragraphs.flatMap((p) => p.sentences.flatMap((s) => s.citations));
  return [...new Set(at.flatMap((c) => nodeAt(subgraph.nodes, c.file, c.line)?.id ?? []))];
}

/**
 * A conversation with the reader's agent, kept on this page only: the server
 * remembers nothing, so each question takes the last turns along.
 */
export class Chat {
  turns = $state.raw<Turn[]>([]);
  #sending = $state.raw<AbortController | null>(null);

  get busy(): boolean {
    return this.#sending !== null;
  }

  /** Asks, one question at a time. Resolves when the turn has its reply, an error or was stopped. */
  async ask(text: string, open: Open = {}): Promise<void> {
    const question = text.trim();
    if (!question || this.busy) return;
    // What Cairn said in the agent's place is not the agent's to go on from.
    const history = this.turns
      .flatMap(({ question, answer: a }) => (a ? [a.reply.author === "agent" ? { question, reply: replyText(a.reply), about: citedNodes(a) } : { question, reply: "", about: [] }] : []))
      .slice(-HISTORY_TURNS);
    const mine = (this.#sending = new AbortController());
    const turn: Turn = { question, answer: null, error: null, stopped: false };
    this.turns = [...this.turns, turn];
    const settle = (over: Partial<Turn>) => {
      this.turns = this.turns.map((t) => (t === turn ? { ...turn, ...over } : t));
    };
    try {
      const body = { question, about: open.about ?? [], reading: open.reading ?? null, history };
      settle({ answer: await post("/api/ask", body, { signal: mine.signal }) });
    } catch (e) {
      settle(mine.signal.aborted ? { stopped: true } : { error: e instanceof Error ? e.message : "The question could not be sent." });
    } finally {
      if (this.#sending === mine) this.#sending = null;
    }
  }

  /** Stops waiting for the reply. */
  stop(): void {
    this.#sending?.abort();
    this.#sending = null;
  }

  /** Starts a new conversation. */
  clear(): void {
    this.stop();
    this.turns = [];
  }
}
