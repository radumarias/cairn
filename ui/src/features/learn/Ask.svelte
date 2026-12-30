<script lang="ts">
  import { tick } from "svelte";
  import type { Schemas } from "../../api/client";
  import { lineOf, samePlace, type Chapter, type Codebase, type Link, type Place, type Stop } from "../../lib/atlas/codebase";
  import { calm } from "../../lib/atlas/keys";
  import { plural, sureText } from "../../lib/atlas/labels";
  import { usersInside, usersOf } from "../../lib/atlas/links";
  import { progress } from "../../lib/atlas/progress.svelte";
  import { bare } from "../../lib/atlas/text";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import Prose from "../../lib/atlas/ui/Prose.svelte";
  import { session } from "../../lib/atlas/session.svelte";
  import { ChatLog } from "../../lib/chat";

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

  type Topic = "short" | "deep" | "used" | "from" | number;
  // It is kept outside this view, so a new graph does not end the conversation. The view is made again for another stop.
  // svelte-ignore state_referenced_locally
  const chat = session.chatAbout(stop.id);
  let log = $state<ReturnType<typeof ChatLog>>();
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

  async function send(e: SubmitEvent) {
    e.preventDefault();
    if (text.trim().length < 3 || chat.busy) return;
    const about = [...new Set(basis.flatMap((p) => p.node ?? cb.file(p.file)?.node ?? []))];
    const asked = text;
    const reply = chat.ask(asked, { about, reading: bare(stop.title) });
    text = "";
    open = null;
    void log?.showLast();
    if ((await reply) && !text) text = asked;
    void log?.showLast();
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
    <input type="text" bind:value={text} maxlength="200" placeholder={chat.turns.length ? "Ask a follow-up" : "Ask in your own words"} aria-label="Your question about this stop" />
    <!-- Ask keeps its place: a second click on it must not land on Stop. -->
    {#if chat.busy}<button type="button" class="ghost" onclick={() => chat.stop()}>Stop</button>{/if}
    <button type="submit" class="ghost sq" aria-label="Ask" disabled={text.trim().length < 3 || chat.busy}><Icon n="send" /></button>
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
        {/if}
      </div>
    {/if}
  </div>
  <div class="ans" class:none={!chat.turns.length}>
    <ChatLog bind:this={log} {chat} label={(c) => cb.spot(cited(c))} oncite={(c) => { onshow(cited(c)); return true; }} />
  </div>
</section>
