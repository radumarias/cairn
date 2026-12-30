<script lang="ts">
  import { go, stopHref } from "../../lib/atlas/address";
  import type { Codebase } from "../../lib/atlas/codebase";
  import { plural } from "../../lib/atlas/labels";
  import { progress } from "../../lib/atlas/progress.svelte";
  import { session } from "../../lib/atlas/session.svelte";
  import Glyph from "../../lib/atlas/ui/Glyph.svelte";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import Prose from "../../lib/atlas/ui/Prose.svelte";
  import ChapterCard from "./ChapterCard.svelte";
  import { seeAgain } from "./quiz";
  import TrailMap from "./TrailMap.svelte";
  import { entryOf, minutesOf, numberWord, stateOf } from "./trail";

  let { cb }: { cb: Codebase } = $props();

  const all = $derived(cb.main.flatMap((c) => c.stops));
  const read = $derived(all.filter((s) => progress.read.has(s.id)).length);
  const started = $derived(progress.read.size > 0);
  const missed = $derived([...cb.stops.values()].filter(({ stop }) => stop.question && progress.again(stop.id)));
  const answered = $derived([...progress.answers.entries()].filter(([id]) => cb.stops.has(id)).map(([, a]) => a));

  const route = $derived(cb.routeStops(progress.route));
  const walk = $derived(route ?? all.map((s) => s.id));
  const finished = $derived(walk.length > 0 && walk.every((id) => progress.read.has(id)));
  /** Where the reader left off, else the next stop that was not read. */
  const next = $derived.by(() => {
    const last = progress.last;
    if (last && cb.stops.has(last) && !progress.read.has(last) && (!route || route.includes(last))) return cb.stops.get(last);
    return cb.stops.get(walk.find((id) => !progress.read.has(id)) ?? walk[0] ?? "");
  });

  /** The chapter that is open. `null`: the one the reader is in. */
  let chosen = $state<string | null>(null);
  const open = $derived(chosen ?? (cb.stops.get(progress.last ?? "")?.chapter ?? cb.main[0])?.id);

  /** Of many chapters the first are shown, and the one that is open. */
  const FIRST = 15;
  let every = $state(false);
</script>

<div class="page home">
  <section class="hero">
    <div class="intro">
      <h1>Learn {cb.name}</h1>
      {#if cb.trail.blurb}<p class="lead"><Prose text={cb.trail.blurb} /></p>{/if}
      <p>
        {#if cb.trail.author === "written"}
          {numberWord(cb.main.length)}
          {cb.main.length === 1 ? "chapter" : "chapters"}, {plural(all.length, "stop")}. Read a little, look at the drawing or the code, answer a question, go on.
        {:else if all.length}
          No agent has written about this codebase yet. This trail comes from its graph alone, so it can show what is where and who calls whom, but not why.
        {:else}
          The graph of this codebase has nothing to walk through yet. The trail starts with the first function that another one calls.
        {/if}
      </p>
      {#if next}
        <a class="btn big" href={stopHref(next.stop.id)}>{finished ? "Walk it again" : started ? "Continue" : "Start the trail"}<Icon n="right" /></a>
        {#if started && !finished}<p class="small next">Next: {next.chapter.title}, <Prose text={next.stop.title} /></p>{/if}
      {/if}
    </div>
    <TrailMap {cb} {route} />
  </section>

  {#if cb.trail.routes.length}
    <section class="routes">
      <h2>How much time do you have?</h2>
      <div role="radiogroup" aria-label="Route">
        {#each cb.trail.routes as r (r.id)}
          {@const stops = (r.stops ?? all.map((s) => s.id)).flatMap((id) => cb.stops.get(id)?.stop ?? [])}
          {@const done = stops.filter((s) => progress.read.has(s.id)).length}
          {@const on = r.stops ? progress.route === r.id : !route}
          <button type="button" role="radio" class="route" class:on aria-checked={on} onclick={() => progress.setRoute(r.stops ? r.id : null)}
            ><strong>{r.title}</strong><span>{r.summary}</span><em>{plural(stops.length, "stop")}, about {minutesOf(stops)} min{done ? `, ${done} done` : ""}</em></button
          >
        {/each}
      </div>
    </section>
  {/if}

  {#if cb.trail.starters.length}
    <section class="starts2">
      <h2>Or start from a question</h2>
      <ul>
        {#each cb.trail.starters as s, i (i)}
          <li>
            <a href={stopHref(s.stop)}><Glyph n={s.glyph} /><span><strong><Prose text={s.question} /></strong><span><Prose text={s.shows} /></span></span></a>
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  <div class="cols">
    <section class="chapters">
      {#if cb.main.length}<h2>Chapters</h2>{/if}
      {#each cb.main as c, i (c.id)}
        {#if every || i < FIRST || open === c.id}
          <ChapterCard chapter={c} n={i + 1} open={open === c.id} onopen={() => (chosen = open === c.id ? "" : c.id)} {route} />
        {/if}
      {/each}
      {#if cb.main.length > FIRST}
        <button type="button" class="link more" onclick={() => (every = !every)}>{every ? "Show fewer" : `Show all ${cb.main.length} chapters`}</button>
      {/if}
    </section>
    <aside class="besides">
      {#if missed.length}
        <section>
          <h2>Questions to see again</h2>
          <p class="small">You missed these the last time. Get one right and it leaves the list.</p>
          <ul class="plain">
            {#each missed as { stop, chapter } (stop.id)}
              <li><button type="button" onclick={() => seeAgain(stop.id)}><strong><Prose text={stop.question!.text} /></strong><span>{chapter.title}</span></button></li>
            {/each}
          </ul>
        </section>
      {/if}
      {#if read > 0}
        <section>
          <h2>So far</h2>
          <dl class="facts">
            <div><dt>Stops read</dt><dd>{read} of {all.length}</dd></div>
            <div><dt>Questions right at the first try</dt><dd>{answered.filter((a) => a.firstTry).length} of {answered.length}</dd></div>
          </dl>
          <button
            type="button"
            class="link"
            onclick={() => {
              progress.forget();
              session.drafts.clear();
              chosen = null;
            }}>Start over</button
          >
        </section>
      {/if}
      {#if cb.trail.author === "graph"}
        <section>
          <h2>Made from the graph</h2>
          <p class="small">
            These chapters say what is where and who uses what. <code>cairn trail write</code> asks your own agent for chapters that also say why, and checks every place they name against the code.
          </p>
        </section>
      {/if}
      {#if cb.aside.length}
        <section>
          <h2>Deeper, made from the graph</h2>
          <p class="small">Cairn builds these for any codebase, with no agent. Their questions are links in the graph.</p>
          <ul class="plain">
            {#each cb.aside as c (c.id)}
              {@const s = stateOf(c, progress.read)}
              <li><button type="button" onclick={() => go(stopHref(entryOf(c, progress.read).id))}><strong>{c.title}</strong><span>{s.done ? `${s.done} of ${s.total}` : plural(s.total, "stop")}</span></button></li>
            {/each}
          </ul>
        </section>
      {/if}
      {#if cb.trail.problems.length}
        <section>
          <h2>To mend in the trail files</h2>
          <p class="small">
            {plural(cb.trail.problems.length, "thing")} in <code>.cairn/trail/</code> could not be used, most often a place in the code that has moved on. <code>cairn trail check</code> says where.
          </p>
          <ul class="plain">
            {#each cb.trail.problems.slice(0, 5) as p, i (i)}<li><span>{p.file}{p.place ? `, ${p.place}` : ""}: {p.message}</span></li>{/each}
          </ul>
        </section>
      {/if}
    </aside>
  </div>
</div>
