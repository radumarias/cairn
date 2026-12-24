<script lang="ts">
  import { atlasHref, homeHref, sheetHref, stopHref } from "../../lib/atlas/address";
  import type { Codebase } from "../../lib/atlas/codebase";
  import { plural } from "../../lib/atlas/labels";
  import { progress } from "../../lib/atlas/progress.svelte";
  import { session } from "../../lib/atlas/session.svelte";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import Prose from "../../lib/atlas/ui/Prose.svelte";
  import Stones from "../../lib/atlas/ui/Stones.svelte";
  import { seeAgain } from "./quiz";

  /**
   * The end of a chapter, or of a route: what the reader can do now, what to
   * see again, and saying it in their own words. `Route` opens it anew for each.
   */
  let { cb, id, ofRoute = false }: { cb: Codebase; id: string; ofRoute?: boolean } = $props();

  // The two have ids of their own, so a route can go by the id of a chapter.
  const chapter = $derived(ofRoute ? undefined : cb.chapter(id));
  const route = $derived(ofRoute ? cb.route(id) : undefined);
  const title = $derived(chapter?.title ?? route?.title ?? "");
  const stops = $derived(chapter?.stops ?? route?.stops?.flatMap((x) => cb.stops.get(x)?.stop ?? []) ?? cb.main.flatMap((c) => c.stops));
  const done = $derived(stops.filter((s) => progress.read.has(s.id)).length);
  const finished = $derived(done === stops.length);
  const asked = $derived(stops.filter((s) => s.question));
  const tried = $derived(asked.filter((s) => progress.answers.has(s.id)));
  const first = $derived(tried.filter((s) => progress.answers.get(s.id)!.firstTry).length);
  const missed = $derived(asked.filter((s) => progress.again(s.id)));
  const following = $derived.by(() => {
    if (!chapter) return undefined;
    const row = chapter.aside ? cb.aside : cb.main;
    return row[row.indexOf(chapter) + 1];
  });

  const note = $derived(progress.notes.get(id));
  const text = $derived(session.drafts.get(id) ?? note?.text ?? "");
  const long = $derived(text.trim().length >= 20);

  /** What was compared is kept as it is changed: there is nothing more to press. */
  function write(to: string) {
    const kept = !!note?.text && !!to.trim();
    if (!kept) session.drafts.set(id, to);
    else {
      session.drafts.delete(id);
      progress.setNote(id, to);
    }
  }
  function tick(i: number, on: boolean) {
    const now = note?.points ?? [];
    progress.setPoints(id, on ? [...now, i] : now.filter((x) => x !== i));
  }
</script>

<div class="page end">
  <div class="pile" aria-hidden="true"><Stones {done} total={stops.length} s={190} /></div>
  <div class="endtext">
    <h1>{finished ? (chapter ? `You finished ${title}` : `You walked the route “${title}”`) : `${title}: ${done} of ${stops.length} stops`}</h1>
    <p class="lead">
      {tried.length ? `${first} of ${tried.length} questions right at the first try.` : asked.length ? "No questions answered yet." : "This one has no questions."}
      {finished ? (tried.length && !missed.length && tried.length === asked.length ? "Nothing to see again." : "") : `${plural(stops.length - done, "stop")} left to read.`}
    </p>
    {#if chapter?.can.length}
      <section>
        <h2>{finished ? "Now you can" : "After this chapter you can"}</h2>
        <ul class="learned">{#each chapter.can as c, i (i)}<li><Icon n="check" /><span><Prose text={c} /></span></li>{/each}</ul>
      </section>
    {/if}
    {#if missed.length}
      <section>
        <h2>To see again</h2>
        <ul class="plain">
          {#each missed as s (s.id)}
            <li><button type="button" onclick={() => seeAgain(s.id)}><strong><Prose text={s.question!.text} /></strong><span><Prose text={s.title} /></span></button></li>
          {/each}
        </ul>
      </section>
    {/if}
    {#if chapter?.explain}
      {@const explain = chapter.explain}
      <section class="explain">
        <h2>Explain it back</h2>
        <p><Prose text={explain.ask} /> Saying it in your own words is the best way to find what is still unclear.</p>
        <textarea rows="4" aria-label="Your explanation" placeholder="In your own words" value={text} oninput={(e) => write(e.currentTarget.value)}></textarea>
        {#if !note?.text}
          <button
            type="button"
            class="btn"
            disabled={!long}
            onclick={() => {
              progress.setNote(id, text);
              session.drafts.delete(id);
            }}>Compare</button
          ><span class="small">{long ? "" : "Write a sentence first."}</span>
        {:else}
          <div class="model">
            <h3>One way to say it</h3>
            <p><Prose text={explain.model} /></p>
            <h3>Did yours say this?</h3>
            {#each explain.points as t, i (i)}
              <label><input type="checkbox" checked={note.points.includes(i)} onchange={(e) => tick(i, e.currentTarget.checked)} /><span><Prose text={t} /></span></label>
            {/each}
            <button
              type="button"
              class="link"
              onclick={() => {
                session.drafts.set(id, text);
                progress.setNote(id, "");
              }}>Write it again</button
            >
          </div>
        {/if}
      </section>
    {/if}
    {#if chapter}<p><a class="link" href={sheetHref(chapter.id)}><Icon n="sheet" s={15} />{chapter.title} on one page, to look things up later</a></p>{/if}
    <div class="endnav">
      {#if following}
        <a class="btn big" href={stopHref(following.stops[0]!.id)}>Next chapter: {following.title}<Icon n="right" /></a>
      {:else}
        <a class="btn big" href={atlasHref}>Explore on your own<Icon n="right" /></a>
      {/if}
      <a class="ghost" href={homeHref}>All chapters</a>
    </div>
  </div>
</div>
