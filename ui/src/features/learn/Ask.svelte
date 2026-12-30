<script lang="ts">
  import { onDestroy, tick } from "svelte";
  import { post, type Schemas } from "../../api/client";
  import { lineOf, samePlace, type Chapter, type Codebase, type Link, type Place, type Stop } from "../../lib/atlas/codebase";
  import { calm } from "../../lib/atlas/keys";
  import { plural, sureText } from "../../lib/atlas/labels";
  import { usersInside, usersOf } from "../../lib/atlas/links";
  import { progress } from "../../lib/atlas/progress.svelte";
  import { bare } from "../../lib/atlas/text";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import Prose from "../../lib/atlas/ui/Prose.svelte";

  /**
   * Questions about the stop that is being read. What the lesson, the graph and
   * the source can answer is answered at once. A question in the reader's own
   * words goes to their local agent, and only when they send it.
   */
  interface Props {
    cb: Codebase;
    chapter: Chapter;
    stop: Stop;
    onshow: (place: Place) => void;
  }
  let { cb, chapter, stop, onshow }: Props = $props();

  type Topic = "short" | "deep" | "used" | "from" | "free" | number;
  let open = $state<Topic | null>(null);
  let text = $state("");
  let box = $state<HTMLElement>();

  /** The places the lesson rests on. */
  const basis = $derived([...stop.parts, ...stop.code].filter((p, i, all) => all.findIndex((q) => samePlace(p, q)) === i));
  const symbol = $derived(stop.parts.map((p) => cb.symbol(p.node)).find((s) => s !== undefined));
  const lines = $derived(basis.reduce((n, p) => n + (p.span ? p.span.end - p.span.start + 1 : (cb.file(p.file)?.lines ?? 0)), 0));
  const users = $derived(symbol ? usersOf(cb, symbol.i) : []);
  const inside = $derived(symbol ? usersInside(cb, symbol.i) : []);

  async function showAnswer() {
    await tick();
    box?.scrollIntoView({ block: "nearest", behavior: calm() ? "auto" : "smooth" });
  }
  function toggle(topic: Topic) {
    open = open === topic ? null : topic;
    void showAnswer();
  }
  async function deeper() {
    if (progress.depth === "deep" || !stop.deep.length) return toggle("deep");
    progress.setDepth("deep");
    open = null;
    await tick();
    document.querySelector(".text .deep")?.scrollIntoView({ block: "center", behavior: calm() ? "auto" : "smooth" });
  }

  // ---- in the reader's own words

  type Asked = { question: string; answer: Schemas["Answer"] | null; error: string | null };
  let asked = $state.raw<Asked | null>(null);
  let sending: AbortController | null = null;
  onDestroy(() => sending?.abort());

  const NOTHING: Record<Schemas["AnswerOutcome"], string> = {
    answered: "Your agent gave no answer.",
    no_agent: "No local agent is ready, so nobody can answer this yet. Choose one or sign in under More, Settings.",
    nothing_retrieved: "Nothing in the graph matches these words. Try the name of a function or a file.",
    no_source: "The graph knows the names, but none of them has code that can be read.",
    not_in_graph: "Your agent read the code that matches and says the answer is not in it.",
    agent_failed: "Your agent could not be run, or it did not answer.",
    no_cited_sentence: "Your agent answered without naming a line that proves it, so the answer is not shown.",
  };

  async function send(e: SubmitEvent) {
    e.preventDefault();
    const question = text.trim();
    if (question.length < 3) return;
    sending?.abort();
    const mine = (sending = new AbortController());
    text = "";
    open = "free";
    asked = { question, answer: null, error: null };
    void showAnswer();
    // The names of the stop's code tell the search where the reader is.
    const here = [...new Set(basis.slice(0, 4).map((p) => cb.symbol(p.node)?.full ?? p.file))].join(", ");
    try {
      const answer = await post("/api/ask", { question: `${question}\n\nAsked while reading “${bare(stop.title)}”${here ? `, which is about ${here}` : ""}.` }, { signal: mine.signal });
      asked = { question, answer, error: null };
    } catch (err) {
      if (mine.signal.aborted) return;
      asked = { question, answer: null, error: err instanceof Error ? err.message : "The question could not be sent." };
    }
    void showAnswer();
  }
  const cited = (c: Schemas["Citation"]): Place => ({ file: c.file, span: { start: c.line, end: c.line } });
</script>

{#snippet place(p: Place)}<button type="button" class="link" onclick={() => onshow(p)}><code>{cb.spot(p, true)}</code></button>{/snippet}

{#snippet user(e: Link, p: Place, where?: string)}
  {@const sure = sureText(e.sure, e.score)}
  <li><button type="button" class="link" onclick={() => onshow(p)}><code>{cb.spot(p)}</code>{#if where}<span> in {where}</span>{/if}{#if sure}<em>{sure}</em>{/if}</button></li>
{/snippet}

{#snippet chip(topic: Topic, label: string, act: () => void, name?: string)}
  <button type="button" class="chip" class:sel={open === topic} aria-pressed={open === topic} onclick={act}><span>{label}{#if name}&nbsp;<code>{name}</code>?{/if}</span></button>
{/snippet}

<section class="ask">
  <h2>Ask about this stop</h2>
  {#if stop.asks.length}
    <div class="told">
      {#each stop.asks as a, i (i)}
        <button type="button" class:on={open === i} aria-expanded={open === i} onclick={() => toggle(i)}><span><Prose text={a.question} /></span><Icon n="down" /></button>
      {/each}
    </div>
  {/if}
  <div class="quick">
    {@render chip("short", "Say it shorter", () => toggle("short"))}
    {@render chip("deep", "Go deeper", deeper)}
    {#if symbol}{@render chip("used", "Who uses", () => toggle("used"), symbol.name)}{/if}
    {@render chip("from", "What is this based on?", () => toggle("from"))}
  </div>
  <form onsubmit={send}>
    <input type="text" bind:value={text} maxlength="200" placeholder="Ask in your own words" aria-label="Your question about this stop" />
    <button type="submit" class="ghost sq" aria-label="Ask" disabled={text.trim().length < 3}><Icon n="send" /></button>
  </form>
  <div bind:this={box} aria-live="polite">
    {#if open !== null}
      <div class="ans">
        {#if typeof open === "number"}
          {@const a = stop.asks[open]!}
          <p><Prose text={a.answer} /></p>
          {#each a.proof as p, i (i)}{@render place(p)}{/each}
        {:else if open === "short"}
          <p>{#if stop.short}<Prose text={stop.short} />{:else}This stop is already one sentence long.{/if}</p>
          {#if stop.comparison}<p class="small">Or as a picture: {stop.comparison}</p>{/if}
        {:else if open === "deep"}
          <p>This is as deep as the lesson goes. The code itself comes next.</p>
          {#if basis[0]}{@render place(basis[0])}{/if}
        {:else if open === "used" && symbol}
          {#if users.length}
            <p>{plural(users.length, "other file")} {users.length === 1 ? "uses" : "use"} it. This comes from the graph, with no agent.</p>
            <ul>{#each users.slice(0, 5) as e (cb.fileOf(e.from))}{@render user(e, lineOf(cb, cb.fileOf(e.from), e.line))}{/each}</ul>
            {#if users.length > 5}<p class="small">and {users.length - 5} more</p>{/if}
          {:else if inside.length}
            <p>Only its own file does. {plural(inside.length, "place")} in it, from the graph, with no agent.</p>
            <ul>
              {#each inside.slice(0, 5) as e (e.from)}
                {@const by = cb.symbols[e.from]!}
                {@render user(e, lineOf(cb, symbol.file, e.line || by.start, by.id), by.name)}
              {/each}
            </ul>
          {:else}
            <p>Nothing in the graph uses it. It may be called in a way the graph cannot follow.</p>
          {/if}
        {:else if open === "from"}
          <p>{chapter.author === "graph" ? "It was made from the graph, with no agent:" : "It rests on"} {plural(basis.length, "place")} in the code, {plural(lines, "line")} in all.</p>
          <ul>{#each basis as p, i (i)}<li>{@render place(p)}</li>{/each}</ul>
          {#if chapter.author === "written"}<p class="small">The text is in <code>.cairn/trail/</code> of this repository.</p>{/if}
        {:else if open === "free" && asked}
          <p class="youask">“{asked.question}”</p>
          {#if asked.error}
            <p role="alert">{asked.error}</p>
          {:else if !asked.answer}
            <p>Your agent is reading the code. This can take a while.</p>
          {:else if asked.answer.outcome === "answered" && asked.answer.answer}
            {#each asked.answer.answer.sentences as s, i (i)}
              <p>{s.text}{#each s.citations as c, k (k)}&nbsp;<button type="button" class="link" onclick={() => onshow(cited(c))}><code>{cb.spot(cited(c))}</code></button>{/each}</p>
            {/each}
          {:else}
            <p>{NOTHING[asked.answer.outcome]}</p>
            {#if asked.answer.subgraph.nodes.some((n) => n.file)}
              <p class="small">What the graph has on it:</p>
              <ul>
                {#each asked.answer.subgraph.nodes.filter((n) => n.file).slice(0, 5) as n (n.id)}
                  <li>{@render place({ file: n.file!, span: n.span, node: n.id })}</li>
                {/each}
              </ul>
            {/if}
          {/if}
        {/if}
      </div>
    {/if}
  </div>
</section>
