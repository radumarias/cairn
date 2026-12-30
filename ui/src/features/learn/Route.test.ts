import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import replied from "../../../../fixtures/api/askQuestion.json";
import atlas from "../../../../fixtures/api/getAtlas.json";
import made from "../../../../fixtures/api/getTrail.json";
import blank from "../../../../fixtures/api/getTrailProgress.json";
import written from "../../../../fixtures/api/getTrail.written.json";
import type { Trail } from "../../lib/atlas/codebase";
import { loader } from "../../lib/atlas/load.svelte";
import { progress } from "../../lib/atlas/progress.svelte";
import { session } from "../../lib/atlas/session.svelte";
import { sized } from "../../lib/atlas/testing";
import Route from "./Route.svelte";

const trail = written as Trail;
const SOURCE = Array.from({ length: 30 }, (_, i) => `line ${i + 1}`).join("\n");
let answer: (path: string, u: URL) => unknown;
let posted: { path: string; body: unknown }[];
let unsize: () => void;

const open = async (hash: string) => {
  history.replaceState(null, "", hash);
  const r = render(Route);
  await waitFor(() => expect(screen.queryByText("Reading the graph…")).not.toBeInTheDocument());
  return r;
};
const go = (hash: string) => {
  location.hash = hash;
  return fireEvent(window, new HashChangeEvent("hashchange"));
};
const press = (key: string) => fireEvent.keyDown(document.body, { key });
/** A line of the code, whose text is painted in pieces. */
const line = (n: number) =>
  waitFor(() => {
    const row = [...document.querySelectorAll<HTMLElement>(".code .ln")].find((e) => e.querySelector(".tx")!.textContent === `line ${n}`);
    expect(row).toBeDefined();
    return row!;
  });
const title = () => screen.getByRole("heading", { level: 1 }).textContent;
const question = () => within(screen.getByRole("region", { name: "Question" }));

beforeEach(() => {
  posted = [];
  answer = (path) => {
    if (path.endsWith("/atlas")) return atlas;
    if (path.endsWith("/trail")) return trail;
    if (path.endsWith("/trail/progress")) return blank;
    if (path.endsWith("/ideas")) return { file: "x", marks: [] };
    if (path.endsWith("/source")) return { file: "x", span: { start: 1, end: 30 }, total_lines: 30, text: SOURCE };
    return null;
  };
  vi.stubGlobal(
    "fetch",
    vi.fn(async (u: URL, init?: RequestInit) => {
      const url = new URL(String(u), "http://x/");
      if (init?.method === "POST") posted.push({ path: url.pathname, body: JSON.parse(String(init.body)) });
      const body = answer(url.pathname, url);
      return new Response(JSON.stringify(body ?? { code: "not_found", message: "no such thing" }), { status: body ? 200 : 404 });
    }),
  );
  unsize = sized(900, 700);
  loader.codebase = null;
  progress.forget();
  progress.setRoute(null);
  progress.setDepth("learn");
  session.arrive(crypto.randomUUID());
});
afterEach(() => {
  unsize();
  vi.unstubAllGlobals();
});

describe("the start page", () => {
  it("shows the trail, the routes and the chapters, with a way in", async () => {
    await open("#/learn");
    expect(title()).toBe("Learn pebble");
    expect(screen.getByRole("link", { name: /Start the trail/ })).toHaveAttribute("href", "#/learn/start-line");
    expect(screen.getByRole("radio", { name: /The whole trail/ })).toBeChecked();
    await fireEvent.click(screen.getByRole("radio", { name: /Two minutes/ }));
    expect(progress.route).toBe("quick");
    expect(screen.getAllByText("The big picture").length).toBeGreaterThan(0);
  });

  it("shows the first of many chapters, and all when asked", async () => {
    const many = structuredClone(trail);
    const [first] = many.chapters;
    for (let i = 0; i < 60; i++) many.chapters.push({ ...structuredClone(first!), id: `more-${i}`, title: `More ${i}`, stops: first!.stops.map((s) => ({ ...s, id: `more-${i}-${s.id}` })) });
    const before = answer;
    answer = (path, u) => (path.endsWith("/trail") ? many : before(path, u));
    await open("#/learn");
    const cards = () => document.querySelectorAll(".chapter").length;
    const main = many.chapters.filter((c) => !c.aside).length;
    expect(cards()).toBe(15);
    // The hill has room for a few of them only.
    expect(document.querySelectorAll(".summit")).toHaveLength(26);
    await fireEvent.click(screen.getByRole("button", { name: `Show all ${main} chapters` }));
    expect(cards()).toBe(main);
  });

  it("goes on where the reader stopped", async () => {
    progress.markRead("start-line");
    progress.setLast("start-store");
    await open("#/learn");
    expect(screen.getByRole("link", { name: /Continue|Go on/ })).toHaveAttribute("href", "#/learn/start-store");
  });

  it("lists what the trail files get wrong, without hiding the trail", async () => {
    await open("#/learn");
    expect(screen.getByText(/no symbol `?MemoryStore::remove`? in src\/store\.rs/)).toBeInTheDocument();
  });

  it("says how to get the reasons when all of it is made from the graph", async () => {
    await open("#/learn");
    expect(screen.queryByText("cairn trail write")).not.toBeInTheDocument();
    cleanup();
    loader.codebase = null;
    const rest = answer;
    answer = (path, u) => (path.endsWith("/trail") ? made : rest(path, u));
    session.arrive(crypto.randomUUID());
    await open("#/learn");
    expect(screen.getByRole("heading", { name: "Made from the graph" })).toBeInTheDocument();
    expect(screen.getByText("cairn trail write")).toBeInTheDocument();
  });

  it("says what is missing when the server does not answer, and tries again", async () => {
    const good = answer;
    answer = () => null;
    history.replaceState(null, "", "#/learn");
    render(Route);
    expect(await screen.findByRole("alert")).toHaveTextContent("no such thing");
    answer = good;
    await fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Learn pebble" })).toBeInTheDocument();
  });
});

describe("a stop", () => {
  it("tells the lesson beside its drawing", async () => {
    await open("#/learn/start-line");
    expect(title()).toBe("A line comes in");
    const lesson = within(screen.getByRole("article", { name: "Lesson" }));
    expect(lesson.getByText(/Stop 1 of 2/)).toBeInTheDocument();
    expect(lesson.getByText("Nothing").tagName).toBe("STRONG");
    expect(lesson.getByText(/The server keeps the values/)).toBeInTheDocument();
    // The picture: the box of the stop, and one to go to another stop.
    expect(document.querySelector(".dia.pic")).toHaveTextContent("Reads and answers");
    expect(document.querySelectorAll(".dia.pic .on, .dia.pic .now").length).toBeGreaterThan(0);
  });

  it("goes forward and back with the keyboard, over the end of a chapter", async () => {
    await open("#/learn/start-line");
    const at = async (hash: string) => {
      expect(location.hash).toBe(hash);
      await go(hash);
    };
    await press("ArrowRight");
    await at("#/learn/start-store");
    expect(progress.read.has("start-line")).toBe(true);
    await press("n");
    await at("#/learn/start/end");
    await go("#/learn/answer-parse");
    await press("p");
    await at("#/learn/start-store");
    await press("ArrowLeft");
    await at("#/learn/start-line");
    await press("p");
    expect(location.hash).toBe("#/learn");
  });

  it("leaves the keys to a field that is being typed in", async () => {
    await open("#/learn/start-line");
    await fireEvent.keyDown(screen.getByRole("textbox"), { key: "n" });
    await fireEvent.keyDown(document.body, { key: "n", ctrlKey: true });
    expect(location.hash).toBe("#/learn/start-line");
  });

  it("changes the stage with d, m and c, and opens the place a number stands for", async () => {
    await open("#/learn/start-line");
    await press("c");
    expect(await line(8)).toBeInTheDocument();
    await press("m");
    expect(document.querySelector("canvas")).toBeInTheDocument();
    await press("d");
    expect(document.querySelector(".dia.pic")).toBeInTheDocument();
    await fireEvent.click(screen.getByRole("button", { name: /MemoryStore|store\.rs:12/ }));
    expect(await line(12)).toBeInTheDocument();
  });

  it("tells less or more, and remembers how much", async () => {
    await open("#/learn/start-line");
    const more = "The loop ends when the input closes.";
    expect(screen.queryByText(more)).not.toBeInTheDocument();
    await fireEvent.click(screen.getByRole("button", { name: "Deep dive" }));
    expect(screen.getByText(more)).toBeInTheDocument();
    await fireEvent.click(screen.getByRole("button", { name: "Overview" }));
    expect(screen.queryByRole("region", { name: "Question" })).not.toBeInTheDocument();
    expect(progress.depth).toBe("overview");
  });

  it("prints what a trail file says as text", async () => {
    const evil = structuredClone(trail);
    evil.chapters[0]!.stops[0]!.body = ['<img src=x onerror="alert(1)"> and <b>bold</b>'];
    evil.chapters[0]!.stops[0]!.title = "<i>A</i>";
    const good = answer;
    answer = (p, u) => (p.endsWith("/trail") ? evil : good(p, u));
    await open("#/learn/start-line");
    expect(title()).toBe("<i>A</i>");
    expect(document.querySelector(".text img, .text b, h1 i")).toBeNull();
    expect(screen.getByText(/onerror="alert\(1\)"/)).toBeInTheDocument();
  });

  it("says so when there is no such stop or chapter", async () => {
    await open("#/learn/gone");
    expect(title()).toBe("There is no such stop");
    await go("#/learn/gone/route");
    expect(title()).toBe("There is no such route");
    await go("#/learn/gone/end");
    expect(title()).toBe("There is no such chapter");
    expect(screen.getByRole("link", { name: "All chapters" })).toHaveAttribute("href", "#/learn");
  });
});

describe("questions", () => {
  it("order: with the digits, a miss gives a hint and never the answer", async () => {
    await open("#/learn/start-line");
    const steps = () => question().getAllByRole("button").filter((b) => b.classList.contains("opt"));
    const at = (text: string) => String(steps().findIndex((b) => b.textContent!.includes(text)) + 1);
    await press(at("The store answers"));
    expect(question().queryByText(/`?run`? reads/)).not.toBeInTheDocument();
    for (const s of ["The line is read", "The line is parsed", "The router decides", "The store answers"]) await press(at(s));
    expect(question().getByRole("heading", { name: "Correct" })).toBeInTheDocument();
    // With a miss on the way it is one to see again.
    expect(progress.answers.get("start-line")).toMatchObject({ right: false, firstTry: false });
    await fireEvent.click(question().getByRole("button", { name: "Ask me again" }));
    expect(question().getByRole("heading", { name: "One to see again" })).toBeInTheDocument();
  });

  it("part: answered in the drawing", async () => {
    await open("#/learn/parts-storage");
    await fireEvent.click(question().getByRole("button", { name: /Answer in the drawing/ }));
    const box = (name: string) => [...document.querySelectorAll<HTMLElement>(".dia.stack button")].find((b) => b.textContent!.includes(name))!;
    await fireEvent.click(box("store and tests"));
    expect(question().getByText(/Not quite/)).toBeInTheDocument();
    await fireEvent.click(box("server and router"));
    expect(question().getByRole("heading", { name: "Correct" })).toBeInTheDocument();
    expect(question().getByText(/Nothing in the store uses the server/)).toBeInTheDocument();
  });

  it("part: another one can be chosen after a word of the lesson", async () => {
    await open("#/learn/parts-storage");
    const chosen = () => document.querySelector(".dia.stack button[aria-pressed=true] strong")?.textContent;
    expect(chosen()).toBe("store and tests");
    await fireEvent.click(screen.getByRole("button", { name: "the server" }));
    expect(chosen()).toBe("server and router");
    await fireEvent.click(screen.getByRole("button", { name: /^store and tests/ }));
    expect(chosen()).toBe("store and tests");
  });

  it("part: the drawing can be looked at again once it is answered", async () => {
    await open("#/learn/parts-storage");
    await fireEvent.click(question().getByRole("button", { name: /Answer in the drawing/ }));
    const box = (name: string) => [...document.querySelectorAll<HTMLElement>(".dia.stack button")].find((b) => b.textContent!.includes(name))!;
    await fireEvent.click(box("server and router"));
    expect(box("server and router").classList).toContain("right");
    await fireEvent.click(box("store and tests"));
    expect(box("store and tests").classList).toContain("sel");
    expect(document.querySelector(".dia.stack .legend")).toHaveTextContent("store and tests");
  });

  it("line: answered in the code", async () => {
    await open("#/learn/g-request-handle");
    await fireEvent.click(question().getByRole("button", { name: /Answer in the code/ }));
    const { lines, at } = trail.chapters.flatMap((c) => c.stops).find((s) => s.id === "g-request-handle")!.question!;
    const { start, end } = at!.span!;
    // Only the lines that are meant can be chosen.
    expect(await screen.findAllByRole("option")).toHaveLength(end - start + 1);
    await fireEvent.click(await line(lines[0] === start ? end : start));
    expect(progress.answers.get("g-request-handle")?.right).toBe(false);
    await fireEvent.click(await line(lines[0]!));
    expect(question().getByRole("heading", { name: "Correct" })).toBeInTheDocument();
  });

  it.each(["found", "shown"])("line: when it is %s the right line is on the stage, whatever was open before", async (how) => {
    await open("#/learn/g-request-handle");
    const { stop } = loader.codebase!.stops.get("g-request-handle")!;
    session.show({ file: "src/store.rs", span: { start: 12, end: 12 } });
    await fireEvent.click(question().getByRole("button", { name: /Answer in the code/ }));
    const right = stop.question!.lines[0]!;
    if (how === "found") await fireEvent.click(await line(right));
    else await fireEvent.click(screen.getAllByRole("button", { name: "Show the answer" })[0]!);
    expect(session.code).toBeNull();
    expect(document.querySelector(".banner.good")).toBeInTheDocument();
    expect((await line(right)).classList).toContain("right");
  });

  it("file: the overview asks it above the map, which waits for the answer", async () => {
    const hard = structuredClone(trail);
    hard.chapters[0]!.stops[1]!.parts = [];
    const good = answer;
    answer = (p, u) => (p.endsWith("/trail") ? hard : good(p, u));
    await open("#/learn/start-store");
    await fireEvent.click(screen.getByRole("button", { name: "Map" }));
    expect(document.querySelector(".banner")).not.toBeInTheDocument();
    await fireEvent.click(screen.getByRole("button", { name: "Overview" }));
    expect(screen.queryByRole("region", { name: "Question" })).not.toBeInTheDocument();
    expect(document.querySelector(".banner")).toHaveTextContent(hard.chapters[0]!.stops[1]!.question!.text.replace(/`/g, ""));
  });

  it("a question to see again is there, also when the reader was in the overview", async () => {
    progress.answered("start-store", false);
    progress.setDepth("overview");
    await open("#/learn");
    const again = screen.getByRole("heading", { name: "Questions to see again" }).closest("section")!;
    await fireEvent.click(within(again).getAllByRole("button")[0]!);
    await go(location.hash);
    expect(question().getByRole("heading", { name: "One to see again" })).toBeInTheDocument();
  });

  it("showing the answer is not knowing it", async () => {
    await open("#/learn/start-store");
    await fireEvent.click(question().getByRole("button", { name: /Answer on the map/ }));
    await fireEvent.click(screen.getAllByRole("button", { name: "Show the answer" })[0]!);
    expect(question().getByRole("heading", { name: "Here is the answer" })).toBeInTheDocument();
    expect(progress.answers.get("start-store")?.right).toBe(false);
  });
});

describe("asking", () => {
  /** An agent answers. */
  const replies = () => {
    const good = answer;
    answer = (p, u) => (p.endsWith("/ask") ? replied : good(p, u));
  };
  const say = async (text: string) => {
    await fireEvent.input(screen.getByRole("textbox"), { target: { value: text } });
    await fireEvent.submit(screen.getByRole("textbox").closest("form")!);
  };

  it("answers a prepared question from the trail, with its proof", async () => {
    await open("#/learn/start-line");
    await fireEvent.click(screen.getByRole("button", { name: "Can two lines be read at once?" }));
    expect(screen.getByText(/reads the next one after it has answered/)).toBeInTheDocument();
    expect(posted.filter((p) => p.path.endsWith("/ask"))).toEqual([]);
  });

  it("gives a free question to the reader's agent, and says so when there is none", async () => {
    await open("#/learn/start-line");
    await say("Why one line at a time?");
    await waitFor(() => expect(posted.some((p) => p.path.endsWith("/ask"))).toBe(true));
    expect(JSON.stringify(posted.find((p) => p.path.endsWith("/ask"))!.body)).toContain("Why one line at a time?");
    expect(await screen.findByText(/no such thing/)).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("textbox")).toHaveValue("Why one line at a time?"));
  });

  it("talks about the stop: the reply has text, and a follow-up knows what was said", async () => {
    replies();
    await open("#/learn/start-line");
    await say("Why one line at a time?");
    expect(await screen.findByText(/A put request ends up in/)).toBeInTheDocument();
    // The first question stays on the page, and the second one is sent with it.
    await say("And then?");
    await waitFor(() => expect(screen.getAllByText(/A put request ends up in/)).toHaveLength(2));
    expect(screen.getByText("Why one line at a time?")).toBeInTheDocument();
    const asks = posted.filter((p) => p.path.endsWith("/ask")).map((p) => p.body as { question: string; reading: string; about: string[]; history: { question: string }[] });
    expect(asks[0]!.question).toBe("Why one line at a time?");
    expect(asks[0]!.reading).toContain(title());
    expect(asks[0]!.about.length).toBeGreaterThan(0);
    expect(asks[0]!.history).toEqual([]);
    expect(asks[1]!.history.map((t) => t.question)).toEqual(["Why one line at a time?"]);
  });

  it("stops waiting for a reply when the reader says so", async () => {
    await open("#/learn/start-line");
    vi.stubGlobal("fetch", vi.fn((_: URL, init?: RequestInit) => new Promise((_ok, no) => init?.signal?.addEventListener("abort", () => no(new DOMException("stopped", "AbortError"))))));
    await say("Why so?");
    // Ask keeps its place, so a second click on it does not stop the question.
    expect(screen.getByRole("button", { name: "Ask" })).toBeDisabled();
    await fireEvent.click(await screen.findByRole("button", { name: "Stop" }));
    expect(await screen.findByText("You stopped this one.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Ask" })).toBeInTheDocument();
  });

  it("keeps the conversation when a new graph makes the view load again, and ends it with the stop", async () => {
    replies();
    await open("#/learn/start-line");
    await say("Why one line at a time?");
    // The view goes while the reply is on its way.
    cleanup();
    await open("#/learn/start-line");
    expect(await screen.findByText(/A put request ends up in/)).toBeInTheDocument();
    expect(screen.getByText("Why one line at a time?")).toBeInTheDocument();
    await go("#/learn/start/end");
    await go("#/learn/start-line");
    expect(screen.queryByText("Why one line at a time?")).not.toBeInTheDocument();
  });

  it("the conversation stays beside the answers of the lesson", async () => {
    replies();
    await open("#/learn/start-line");
    await say("Why one line at a time?");
    await screen.findByText(/A put request ends up in/);
    const shorter = screen.getByRole("button", { name: "Say it shorter" });
    await fireEvent.click(shorter);
    expect(shorter).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByText(/A put request ends up in/)).toBeInTheDocument();
    // A new question is about the conversation again.
    await say("And then?");
    expect(shorter).toHaveAttribute("aria-pressed", "false");
  });

  it("a citation shows its line again after the stage has moved on", async () => {
    replies();
    await open("#/learn/start-line");
    await say("Why?");
    await screen.findByText(/A put request ends up in/);
    const cite = document.querySelector<HTMLElement>(".cite")!;
    await fireEvent.click(cite);
    expect(session.stage).toBe("code");
    await press("m");
    expect(session.stage).toBe("map");
    await fireEvent.click(cite);
    expect(session.stage).toBe("code");
  });

  it("a citation of a reply shows its line on the stage", async () => {
    replies();
    await open("#/learn/start-line");
    await say("Why?");
    await fireEvent.click(await screen.findByRole("button", { name: /router\.rs.*17/ }));
    await line(17);
    expect(screen.queryByRole("region", { name: /Code at/ })).not.toBeInTheDocument();
  });
});

describe("the end of a chapter, and the chapter on one page", () => {
  it("ends a route as a route, also when a chapter has the same id", async () => {
    const same = structuredClone(trail);
    same.routes[1]!.id = "start";
    const good = answer;
    answer = (p, u) => (p.endsWith("/trail") ? same : good(p, u));
    await open("#/learn/start-line");
    progress.setRoute("start");
    for (const next of ["#/learn/answer-parse", "#/learn/start/route"]) {
      await press("n");
      expect(location.hash).toBe(next);
      await go(next);
    }
    expect(title()).toBe("You walked the route “Two minutes”");
    await go("#/learn/start/end");
    expect(title()).toBe("The big picture: 1 of 2 stops");
  });

  it("compares the reader's own words with the points to look for", async () => {
    await open("#/learn/start/end");
    expect(title()).toMatch(/The big picture: 0 of 2 stops/);
    const field = screen.getByRole("textbox");
    expect(screen.getByRole("button", { name: "Compare" })).toBeDisabled();
    await fireEvent.input(field, { target: { value: "It reads and answers." } });
    // A new graph makes the view load again. What is half written stays.
    cleanup();
    await open("#/learn/start/end");
    expect(screen.getByRole("textbox")).toHaveValue("It reads and answers.");
    await fireEvent.click(screen.getByRole("button", { name: "Compare" }));
    expect(screen.getByText(/It reads a line, decides what is asked/)).toBeInTheDocument();
    expect(progress.notes.get("start")?.text).toBe("It reads and answers.");
    // What is changed now has no button to keep it, so it is kept as it is written.
    await fireEvent.click(screen.getByRole("checkbox", { name: "One line at a time" }));
    await fireEvent.input(screen.getByRole("textbox"), { target: { value: "It reads one line and answers." } });
    expect(progress.notes.get("start")).toEqual({ text: "It reads one line and answers.", points: [0] });
    cleanup();
    session.arrive("start/page");
    await open("#/learn/start/end");
    expect(screen.getByRole("textbox")).toHaveValue("It reads one line and answers.");
  });

  it("keeps what is half written while the reader looks something up", async () => {
    await open("#/learn/start/end");
    await fireEvent.input(screen.getByRole("textbox"), { target: { value: "It reads and" } });
    await go("#/learn/start/page");
    await go("#/learn/start/end");
    expect(screen.getByRole("textbox")).toHaveValue("It reads and");
    expect(progress.notes.get("start")).toBeUndefined();
  });

  it("forgets what is half written when the reader starts over", async () => {
    progress.markRead("start-line");
    await open("#/learn/start/end");
    await fireEvent.input(screen.getByRole("textbox"), { target: { value: "It reads and" } });
    await go("#/learn");
    await fireEvent.click(screen.getByRole("button", { name: "Start over" }));
    await go("#/learn/start/end");
    expect(screen.getByRole("textbox")).toHaveValue("");
  });

  it("puts the answer, the proof and what is left out on one page", async () => {
    await open("#/learn/start/page");
    expect(title()).toBe("The big picture");
    expect(screen.getByText("What is pebble made of?")).toBeInTheDocument();
    expect(screen.getByText("What happens when the input closes.")).toBeInTheDocument();
    await fireEvent.click(screen.getAllByRole("button", { name: /server\.rs:8/ })[0]!);
    expect(await line(8)).toBeInTheDocument();
  });

  it("shows another place of the drawing in the place of the one that is open", async () => {
    const drawn = structuredClone(trail);
    const [run, get] = drawn.chapters[0]!.stops.map((s) => s.parts[0]!);
    Object.assign(drawn.chapters[0]!, { stage: "own", drawing: { kind: "chain", data: { nodes: [run, get] } } });
    const good = answer;
    answer = (p, u) => (p.endsWith("/trail") ? drawn : good(p, u));
    await open("#/learn/start/page");
    const [first, second] = [...document.querySelectorAll(".cnode")];
    const shown = () => document.querySelector(".peek .path")?.textContent;
    await fireEvent.click(first!);
    expect(shown()).toBe("server.rs");
    await fireEvent.click(second!);
    expect(shown()).toBe("store.rs");
    await fireEvent.click(second!);
    expect(shown()).toBeUndefined();
  });

  it("does not give away a file that has to be found first", async () => {
    const hard = structuredClone(trail);
    hard.chapters[0]!.stops[1]!.parts = [];
    const good = answer;
    answer = (p, u) => (p.endsWith("/trail") ? hard : good(p, u));
    await open("#/learn/start/page");
    expect(screen.getByRole("link", { name: "Find the file first" })).toHaveAttribute("href", "#/learn/start-store");
  });
});

it("a drawing of a stop's own begins anew, also in a chapter that shares one", async () => {
  const drawn = structuredClone(trail);
  const chapter = drawn.chapters[0]!;
  const [run, get] = chapter.stops.map((s) => s.parts[0]!);
  const chain = (title: string) => ({ kind: "chain", data: { chains: [title, `Second ${title}`].map((label) => ({ label, title: label, nodes: [run, get], links: [] })) } });
  Object.assign(chapter, { stage: "own", drawing: { kind: "ring", data: {} } });
  chapter.stops.forEach((s, i) => Object.assign(s, { drawing: chain(`chain ${i}`), question: null, view: null }));
  const good = answer;
  answer = (p, u) => (p.endsWith("/trail") ? drawn : good(p, u));
  await open(`#/learn/${chapter.stops[0]!.id}`);
  await fireEvent.click(screen.getByRole("button", { name: "Second chain 0" }));
  expect(screen.getByRole("button", { name: "Second chain 0" })).toHaveAttribute("aria-pressed", "true");
  await go(`#/learn/${chapter.stops[1]!.id}`);
  expect(screen.getByRole("button", { name: "chain 1" })).toHaveAttribute("aria-pressed", "true");
});

it("another way of a flow stands in for the stops until its last step", async () => {
  await open("#/learn/answer-parse");
  const ways = trail.flows[0]!.ways;
  await fireEvent.click(screen.getByRole("button", { name: ways[1]!.title }));
  // It opens at the first step that is not the same.
  expect(ways[1]!.steps).toEqual(["parse", "look", "none"]);
  expect(screen.getByText(/Step 3 of 3/)).toBeInTheDocument();
  expect(title()).toBe("There is no value");
  await press("p");
  expect(screen.getByText(/Step 2 of 3/)).toBeInTheDocument();
  await press("n");
  await press("n");
  expect(screen.getByText(/Stop 1 of 2/)).toBeInTheDocument();
  expect(location.hash).toBe("#/learn/answer-parse");
});

it("another stop of the chapter is that stop, and not another way of its flow", async () => {
  await open("#/learn/answer-parse");
  const { ways } = trail.flows[0]!;
  await fireEvent.click(screen.getByRole("button", { name: ways[1]!.title }));
  expect(screen.getByText(/Step 3 of 3/)).toBeInTheDocument();
  const second = trail.chapters.find((c) => c.stops.some((s) => s.id === "answer-parse"))!.stops[1]!;
  await go(`#/learn/${second.id}`);
  expect(title()).toBe(second.title);
  expect(screen.getByText(/Stop 2 of 2/)).toBeInTheDocument();
});

it("a way chosen in Flows is not the one of a chapter", async () => {
  session.flowWay[trail.flows[0]!.id] = trail.flows[0]!.ways[1]!.id;
  await open("#/learn/answer-parse");
  expect(screen.getByText(/Stop 1 of 2/)).toBeInTheDocument();
});

/** The steps that a drawing of a flow shows by name, and the one that is told now. */
const drawn = () => {
  const steps = [...document.querySelectorAll(".dia.flow .step")];
  return { shown: steps.map((e) => e.textContent), now: steps.find((e) => e.hasAttribute("aria-current"))?.getAttribute("aria-label") };
};
/** The trail, with changes that last for one test. */
function changed(change: (t: Trail) => void) {
  const t = structuredClone(trail);
  change(t);
  const before = answer;
  answer = (path, u) => (path.endsWith("/trail") ? t : before(path, u));
}

it("the drawing of a flow marks the step of the stop, also when some steps have no stop", async () => {
  await open("#/learn/answer-back");
  expect(drawn().now).toBe("Step 3: the value");
  await fireEvent.click(screen.getByRole("button", { name: /^Step 1:/ }));
  await go(location.hash);
  expect([location.hash, drawn().now]).toEqual(["#/learn/answer-parse", "Step 1: get name"]);
  // Nothing tells the second step: the stop after it does.
  await fireEvent.click(screen.getByRole("button", { name: /^Step 2:/ }));
  expect(location.hash).toBe("#/learn/answer-back");
});

it("a stop about a step of another way draws that way, and leads back to the usual one", async () => {
  changed((t) => {
    const { stops } = t.chapters.find((c) => c.id === "answer")!;
    stops.push({ ...structuredClone(stops[1]!), id: "answer-none", step: "none" });
  });
  const { ways } = trail.flows[0]!;
  await open("#/learn/answer-none");
  expect(drawn()).toMatchObject({ now: "Step 3: nothing" });
  const way = (i: number) => screen.getByRole("button", { name: ways[i]!.title });
  expect(way(1)).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByText(ways[1]!.when[0]!)).toBeInTheDocument();
  await fireEvent.click(way(1));
  expect(location.hash).toBe("#/learn/answer-none");
  expect(screen.getByText(/Stop 3 of 3/)).toBeInTheDocument();
  await fireEvent.click(way(0));
  expect(location.hash).toBe("#/learn/answer-back");
});

it("a stop whose step is on no way has the whole flow beside it", async () => {
  changed((t) => {
    t.flows[0]!.ways[1]!.steps = ["parse"];
    t.chapters.find((c) => c.id === "answer")!.stops[1]!.step = "none";
  });
  await open("#/learn/answer-back");
  expect(drawn()).toEqual({ shown: ["1get name", '2get("name")', "3the value"], now: undefined });
});

it("the page of a chapter leads from a step to the stop about it", async () => {
  await open("#/learn/answer/page");
  await fireEvent.click(screen.getByRole("button", { name: /^Step 3:/ }));
  expect(location.hash).toBe("#/learn/answer-back");
});

it("a name that is there twice does not break a page", async () => {
  changed((t) => {
    t.starters = [t.starters[0]!, t.starters[0]!];
    t.picture!.arrows = [...t.picture!.arrows, ...t.picture!.arrows];
    t.routes[1]!.stops = ["start-line", "answer-parse", "start-line"];
    t.flows[0]!.ways[0]!.when = ["Always", "Always"];
  });
  await open("#/learn");
  expect(screen.getAllByRole("link", { name: /What is pebble made of/ })).toHaveLength(2);
  progress.setRoute("quick");
  await go("#/learn/start-line");
  expect(screen.getByText(/Stop 1 of 3/)).toBeInTheDocument();
  expect(document.querySelector(".dia.pic")).toHaveTextContent("Reads and answers");
  await go("#/learn/answer-parse");
  expect(screen.getAllByText("Always")).toHaveLength(2);
});
