import { afterEach, beforeEach, expect, it, vi } from "vitest";
import answered from "../../../../fixtures/api/askQuestion.json";
import noAgent from "../../../../fixtures/api/askQuestion.no-agent.json";
import notInGraph from "../../../../fixtures/api/askQuestion.not-in-graph.json";
import type { Schemas } from "../../api/client";
import { Chat, HISTORY_TURNS, replyText } from "./chat.svelte";

let sent: Schemas["Question"][];
let reply: (init: RequestInit) => Promise<Response> | Response;
beforeEach(() => {
  sent = [];
  reply = () => new Response(JSON.stringify(answered));
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_: URL, init: RequestInit) => {
      sent.push(JSON.parse(String(init.body)));
      return reply(init);
    }),
  );
});
afterEach(() => vi.unstubAllGlobals());

/** A server that never answers, until the request is stopped. */
const silent = (init: RequestInit) =>
  new Promise<Response>((_, reject) => init.signal!.addEventListener("abort", () => reject(new DOMException("stopped", "AbortError"))));

it("sends the question with what is on screen, and keeps the reply", async () => {
  const chat = new Chat();
  const done = chat.ask("  Where does a put go? ", { about: ["a"], reading: "Puts" });
  expect(chat.busy).toBe(true);
  expect(chat.turns[0]).toMatchObject({ question: "Where does a put go?", answer: null });
  await done;
  expect(chat.busy).toBe(false);
  expect(sent).toEqual([{ question: "Where does a put go?", about: ["a"], reading: "Puts", history: [] }]);
  expect(chat.turns[0]!.answer!.outcome).toBe("answered");
});

it("sends what was said before, with the nodes the reply cited", async () => {
  const chat = new Chat();
  await chat.ask("Where does a put go?");
  reply = () => new Response(JSON.stringify(notInGraph));
  await chat.ask("For how long?");
  expect(sent[1]!.history).toEqual([
    {
      question: "Where does a put go?",
      reply: replyText(answered.reply as Schemas["Reply"]),
      about: ["store_memorystore", "router_router_route", "store_memorystore_put"],
    },
  ]);
  for (let i = 0; i < 9; i++) await chat.ask(`q${i}`);
  expect(sent.at(-1)!.history).toHaveLength(HISTORY_TURNS);
  expect(sent.at(-1)!.history.at(-1)!.question).toBe("q7");
});

it("does not tell the agent that it said what Cairn said in its place", async () => {
  const chat = new Chat();
  reply = () => new Response(JSON.stringify(noAgent));
  await chat.ask("Where does a put go?");
  await chat.ask("And why?");
  expect(sent[1]!.history).toEqual([{ question: "Where does a put go?", reply: "", about: [] }]);
});

it("asks one thing at a time, and nothing when there is nothing to ask", async () => {
  reply = silent;
  const chat = new Chat();
  await chat.ask("   ");
  const first = chat.ask("one");
  await chat.ask("two");
  expect(chat.turns.map((t) => t.question)).toEqual(["one"]);
  chat.stop();
  await first;
});

it("a stopped or failed question stays on screen and out of the history", async () => {
  const chat = new Chat();
  reply = silent;
  const waiting = chat.ask("one");
  chat.stop();
  await waiting;
  expect(chat.turns[0]).toMatchObject({ answer: null, error: null, stopped: true });
  expect(chat.busy).toBe(false);
  reply = () => new Response(JSON.stringify({ code: "internal", message: "it broke" }), { status: 500 });
  await chat.ask("two");
  expect(chat.turns[1]!.error).toBe("it broke");
  reply = () => new Response(JSON.stringify(answered));
  await chat.ask("three");
  expect(sent.at(-1)!.history).toEqual([]);
});

it("starts again, and forgets a question that is still on its way", async () => {
  const chat = new Chat();
  await chat.ask("one");
  reply = silent;
  const waiting = chat.ask("two");
  chat.clear();
  await waiting;
  expect(chat.turns).toEqual([]);
  expect(chat.busy).toBe(false);
  reply = () => new Response(JSON.stringify(answered));
  await chat.ask("three");
  expect(sent.at(-1)!.history).toEqual([]);
});
