<script lang="ts">
  import { go, homeHref, stopHref } from "../../lib/atlas/address";
  import type { Hit } from "../../lib/atlas/camera";
  import { samePlace, type Codebase, type Place, type Stop } from "../../lib/atlas/codebase";
  import Flow from "../../lib/atlas/diagrams/Flow.svelte";
  import Picture from "../../lib/atlas/diagrams/Picture.svelte";
  import Ways from "../../lib/atlas/diagrams/Ways.svelte";
  import { plural } from "../../lib/atlas/labels";
  import { allOf } from "../../lib/atlas/links";
  import { progress } from "../../lib/atlas/progress.svelte";
  import { unpinned } from "../../lib/atlas/text";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import MapView from "../../lib/atlas/ui/MapView.svelte";
  import Prose from "../../lib/atlas/ui/Prose.svelte";
  import { drawingOf } from "./drawings";
  import Drawing from "./drawings/Drawing.svelte";
  import Peek from "./Peek.svelte";
  import StackStop from "./StackStop.svelte";
  import Trap from "./Trap.svelte";
  import { byFile, entryOf, isLocked, sourceOf } from "./trail";
  import { stopFrom, walkOf } from "./view";

  /**
   * One chapter on one page: its question, a short answer, what it said with
   * the lines behind it, the drawing, what is easy to get wrong, and what the
   * page leaves out. `Route` makes sure that there is such a chapter.
   */
  let { cb, id }: { cb: Codebase; id: string } = $props();

  const chapter = $derived(cb.chapter(id)!);
  const stops = $derived(chapter.stops);
  const walk = $derived(walkOf(cb, chapter, undefined));
  const traps = $derived(stops.filter((s) => s.trap));
  /** The first stop of a chapter in layers says what the arrows mean, so the second one has the better example. */
  const focused = $derived([stops[1], ...stops].find((s) => s?.part) ?? stops[0]!);
  const locked = (s: Stop) => isLocked(s, progress.answers.get(s.id)?.right ?? false);

  /** The code that is open, and the part of the page it belongs to. */
  let peek = $state.raw<{ where: string; place: Place } | null>(null);
  /** The same place once more closes it; another one of the same drawing takes its place. */
  const look = (where: string, place: Place) => (peek = peek?.where === where && samePlace(peek.place, place) ? null : { where, place });
  const close = () => (peek = null);

  const places = $derived(chapter.stage === "map" ? byFile(stops.flatMap((s) => (locked(s) ? [] : (sourceOf(s) ?? [])))) : []);
  const files = $derived(places.flatMap(({ anchor }) => cb.file(anchor.file)?.i ?? []));
  const scene = $derived({ shown: allOf(cb), symbols: false, colour: "category" as const, focus: files });
  function onmap(hit: Hit | null) {
    const place = hit?.type === "file" ? places.find((p) => p.anchor.file === cb.files[hit.i]!.path) : undefined;
    if (place) look("map", place.anchor);
  }
  const toStop = (s: Stop | undefined) => {
    if (s) go(stopHref(s.id));
  };
</script>

{#snippet code(where: string)}{#if peek?.where === where}<Peek {cb} place={peek.place} onclose={close} />{/if}{/snippet}

<div class="page sheet">
  <header>
    <a class="up" href={stopHref(stops[0]!.id)}><Icon n="left" s={14} />Walk this chapter</a>
    <h1>{chapter.title}</h1>
    {#if chapter.sheet}
      <p class="ask1">{chapter.sheet.question}</p>
      <p class="lead"><Prose text={chapter.sheet.answer} /></p>
    {:else}
      <p class="lead"><Prose text={chapter.goal} /></p>
    {/if}
  </header>

  {#if chapter.stage === "picture" && cb.trail.picture}
    <section class="draw p"><Picture {cb} picture={cb.trail.picture} {stops} at={0} read={progress.read} onstop={(i) => toStop(stops[i])} /></section>
  {:else if walk}
    <section class="draw f"><Flow flow={walk.flow} steps={walk.steps} at={-1} all onstep={(i) => toStop(stopFrom(chapter, walk.steps, i))} /></section>
  {:else if chapter.stage === "stack" && cb.trail.stack}
    <section class="draw s"><StackStop stack={cb.trail.stack} stop={focused} /></section>
  {:else if chapter.drawing && drawingOf(chapter.drawing.kind)}
    <section class="draw i"><Drawing {cb} {chapter} drawing={chapter.drawing} sheet onshow={(p) => look("drawing", p)} /></section>
    {@render code("drawing")}
  {:else if files.length > 1}
    <section class="draw m"><MapView {cb} {scene} pins={files.map((file, i) => ({ file, n: i + 1 }))} onpick={onmap} /></section>
    {@render code("map")}
  {/if}

  <section>
    <h2>What it says, and where it says so</h2>
    <ol class="facts1">
      {#each stops as s, i (s.id)}
        {@const source = sourceOf(s)}
        <li>
          <i>{i + 1}</i>
          <div>
            <a href={stopHref(s.id)}><strong><Prose text={s.title} /></strong></a>
            <p><Prose text={s.short || unpinned(s.body[0] ?? "")} /></p>
            {#if locked(s)}
              <a class="link small" href={stopHref(s.id)}>Find the file first</a>
            {:else if source}
              {@const symbol = cb.symbol(source.node)}
              <button type="button" class="link" aria-expanded={peek?.where === s.id} onclick={() => look(s.id, source)}><code>{cb.spot(source)}</code>{#if symbol}<span>{symbol.full}</span>{/if}</button>
            {/if}
            {@render code(s.id)}
          </div>
        </li>
      {/each}
    </ol>
  </section>

  {#if walk && walk.flow.ways.length > 1}
    <section><h2>The ways it can go</h2><Ways flow={walk.flow} /></section>
  {/if}
  {#if traps.length}
    <section>
      <h2>Easy to get wrong</h2>
      <div class="traps">{#each traps as s (s.id)}<Trap {cb} trap={s.trap!} heading={false} onshow={(p) => look(`trap ${s.id}`, p)} />{/each}</div>
      {#each traps as s (s.id)}{@render code(`trap ${s.id}`)}{/each}
    </section>
  {/if}
  {#if chapter.sheet?.left_out.length}
    <section>
      <h2>What this page does not tell you</h2>
      <ul class="nots">{#each chapter.sheet.left_out as t, i (i)}<li><Prose text={t} /></li>{/each}</ul>
    </section>
  {/if}
  <p class="small">
    {chapter.author === "graph"
      ? "Made from the graph, with no agent. An agent would add the short answer and the reasons."
      : `${stops.filter((s) => progress.read.has(s.id)).length} of ${plural(stops.length, "stop")} read.`}
    {cb.commit ? `The code is ${cb.name} at commit ${cb.commit.slice(0, 7)}.` : ""}
  </p>
  <div class="endnav">
    <a class="btn big" href={stopHref(entryOf(chapter, progress.read).id)}>Walk this chapter<Icon n="right" /></a><a class="ghost" href={homeHref}>All chapters</a>
  </div>
</div>
