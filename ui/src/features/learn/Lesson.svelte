<script lang="ts">
  import { tick, untrack } from "svelte";
  import { endHref, go, homeHref, routeEndHref, stopHref } from "../../lib/atlas/address";
  import { samePlace, type Codebase, type Place } from "../../lib/atlas/codebase";
  import { phaseOf } from "../../lib/atlas/diagrams/flow";
  import { sureText } from "../../lib/atlas/labels";
  import { dark, fileKey, hold, lampEvents, paintLamp } from "../../lib/atlas/lamp.svelte";
  import { progress } from "../../lib/atlas/progress.svelte";
  import { session } from "../../lib/atlas/session.svelte";
  import { bare, linkWords, unpinned } from "../../lib/atlas/text";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import Prose from "../../lib/atlas/ui/Prose.svelte";
  import Seg from "../../lib/atlas/ui/Seg.svelte";
  import Stones from "../../lib/atlas/ui/Stones.svelte";
  import { viewKeyBlocked } from "../shortcuts/shortcuts";
  import Ask from "./Ask.svelte";
  import Question from "./Question.svelte";
  import Rail from "./Rail.svelte";
  import Refs from "./Refs.svelte";
  import Stage from "./Stage.svelte";
  import Trap from "./Trap.svelte";
  import { quizOf } from "./quiz";
  import { isLocked, partOfFile, stopOfStep, wordsOf } from "./trail";
  import { codeOf, diagramOf, firstView, walkOf } from "./view";

  /** One stop: the stage, the lesson, and the way on. */
  let { cb, id }: { cb: Codebase; id: string } = $props();

  // `Route` makes sure that there is a stop with this id.
  const here = $derived(cb.stops.get(id)!);
  const chapter = $derived(here.chapter);
  const walk = $derived(walkOf(cb, chapter, session.way[chapter.flow ?? ""]));

  // On another way of a flow its steps stand in for the stops, until the reader comes back.
  const other = $derived(walk?.other ? walk.steps.map((s) => chapter.stops.find((x) => x.step === s.id) ?? stopOfStep(chapter, s)) : null);
  const route = $derived(other ? null : cb.routeStops(progress.route));
  const onRoute = $derived(route?.includes(id) ?? false);
  const row = $derived(other ?? (onRoute ? route!.flatMap((x) => cb.stops.get(x)?.stop ?? []) : chapter.stops));
  const at = $derived(other ? Math.min(session.wayStep, other.length - 1) : row.findIndex((s) => s.id === id));
  const stop = $derived(row[at] ?? here.stop);
  const chapters = $derived(chapter.aside ? cb.aside : cb.main);

  const z = $derived(quizOf(stop.id));
  const locked = $derived(isLocked(stop, z.done));
  const diagram = $derived(diagramOf(cb, chapter, stop, walk));
  const view = $derived(session.stage ?? firstView(chapter, stop, diagram));
  const depth = $derived(progress.depth);

  function show(place: Place) {
    session.show(place);
  }

  // ---- the way on

  function next() {
    if (other && walk) {
      if (at < other.length - 1) goWayStep(at + 1);
      else {
        session.way[walk.flow.id] = undefined;
        session.resetStage();
      }
      return;
    }
    progress.markRead(stop.id);
    const to = row[at + 1];
    go(to ? stopHref(to.id) : onRoute && progress.route ? routeEndHref(progress.route) : endHref(chapter.id));
  }
  function back() {
    if (other) {
      if (at > 0) goWayStep(at - 1);
      return;
    }
    const before = row[at - 1] ?? (onRoute ? undefined : chapters[chapters.indexOf(chapter) - 1]?.stops.at(-1));
    go(before ? stopHref(before.id) : homeHref);
  }
  function goWayStep(i: number) {
    session.wayStep = i;
    session.resetStage();
  }
  const nextName = $derived(row[at + 1]?.title ?? (onRoute ? "The end of this route" : "End of the chapter"));
  const crumb = $derived(other ? "What if" : onRoute ? cb.trail.routes.find((r) => r.id === progress.route)?.title : chapter.title);

  function onkeydown(e: KeyboardEvent) {
    if (viewKeyBlocked(e)) return;
    // The code and the map take the arrow keys themselves.
    const free = !(e.target instanceof Element && e.target.closest(".codebox, canvas"));
    if ((e.key === "ArrowRight" || e.key === "n") && free) next();
    else if ((e.key === "ArrowLeft" || e.key === "p") && free) back();
    else if (e.key === "d" && !locked && diagram) session.stage = "diagram";
    else if (e.key === "m") session.stage = "map";
    else if (e.key === "c" && !locked && codeOf(stop)) session.stage = "code";
    else return;
    e.preventDefault();
  }

  // ---- arriving at a stop

  let text = $state<HTMLElement>();
  let root = $state<HTMLElement>();
  $effect(() => {
    void stop.id;
    untrack(() => {
      if (!other) progress.setLast(stop.id);
      dark();
      if (session.toQuestion) {
        session.toQuestion = false;
        void tick().then(() => text?.querySelector("#question")?.scrollIntoView({ block: "center" }));
        return;
      }
      if (text) text.scrollTop = 0;
      // In a narrow window the whole page scrolls.
      root?.closest(".ws-canvas")?.scrollTo?.(0, 0);
    });
  });
  $effect(() => {
    void [stop, view, depth, z];
    paintLamp();
  });

  // ---- the lesson

  const words = $derived(wordsOf(cb, chapter, walk?.flow));
  const linked = $derived(linkWords([...stop.body, ...stop.deep], words));
  const body = $derived(linked.slice(0, stop.body.length));
  const deep = $derived(linked.slice(stop.body.length));
  /** What the place with this number lights up: its file on the map, and its part of the drawing. */
  function keyOf(n: number): string | undefined {
    const p = stop.parts[n - 1];
    const file = p && cb.file(p.file);
    if (!file) return undefined;
    const parts = chapter.stage === "picture" ? cb.trail.picture?.boxes : chapter.stage === "stack" ? cb.trail.stack?.parts : undefined;
    return [parts && partOfFile(parts, file.path), fileKey(file.i)].filter(Boolean).join(" ");
  }
  const onpin = (n: number) => {
    const p = stop.parts[n - 1];
    if (p) show(p);
  };
  const onword = $derived(
    locked || !diagram
      ? undefined
      : (key: string) => {
          hold(key);
          session.stage = "diagram";
        },
  );
  /** The code that is on the stage, and the number of its place in the lesson. */
  const now = $derived(view === "code" ? (session.code ?? codeOf(stop)) : null);
  const active = $derived(now ? stop.parts.findIndex((p) => samePlace(p, now)) + 1 : 0);
  /** The short sentence, unless the lesson begins with it. */
  const lead = $derived(stop.short && (depth === "overview" || !stop.body.some((b) => unpinned(b).startsWith(stop.short.replace(/…$/, "")))) ? stop.short : "");
  const guessed = $derived(stop.parts[0]?.confidence === "INFERRED" ? sureText(1, stop.parts[0].score) : null);
  const phase = $derived(walk && phaseOf(walk.flow, stop.step));
  const opens = (i: number) => !!walk && i > 0 && phaseOf(walk.flow, row[i]?.step) !== phaseOf(walk.flow, row[i - 1]?.step);
</script>

<svelte:window {onkeydown} />

<div class="lesson" class:railed={session.rail} bind:this={root} {...lampEvents}>
  <Rail {chapters} {chapter} stop={stop.id} />
  <Stage {cb} {chapter} {stop} at={other ? at : here.index} {walk} {view} {diagram} {locked} onshow={show} />
  <article class="card" aria-label="Lesson">
    <header>
      <div class="crumb"><a href={homeHref}>{crumb}</a><span>{other ? "Step" : "Stop"} {at + 1} of {row.length}{phase ? `: ${phase.title}` : ""}</span></div>
      <Seg
        small
        label="How much to tell"
        value={depth}
        options={[
          { value: "overview", title: "Overview", tip: "One sentence per stop" },
          { value: "learn", title: "Learn", tip: "The lesson and a question" },
          { value: "deep", title: "Deep dive", tip: "The lesson and what lies beneath it" },
        ]}
        onchange={(d) => progress.setDepth(d)}
      />
      <nav class="bar" aria-label="Stops">
        {#each row as s, i (i)}
          <button
            type="button"
            class:now={i === at}
            class:opens={opens(i)}
            class:done={progress.read.has(s.id) || (!!other && i < at)}
            title={bare(s.title)}
            aria-label="Go to {i + 1}: {bare(s.title)}"
            aria-current={i === at ? "step" : undefined}
            onclick={() => (other ? goWayStep(i) : go(stopHref(s.id)))}
          ></button>
        {/each}
      </nav>
    </header>
    <div class="text" bind:this={text}>
      <h1><Prose text={stop.title} /></h1>
      {#if guessed}<p class="tag" title="How sure Cairn is that this call exists">{guessed}</p>{/if}
      {#if lead}<p class="lead"><Prose text={lead} /></p>{/if}
      {#if depth !== "overview" || !stop.short}
        {#each body as b, i (i)}<p><Prose text={b} {onpin} {active} {keyOf} {onword} /></p>{/each}
      {/if}
      {#if depth !== "overview"}
        {#if depth === "deep" && deep.length}
          <div class="deep">
            <h2>Beneath the surface</h2>
            {#each deep as b, i (i)}<p><Prose text={b} {onpin} {active} {keyOf} {onword} /></p>{/each}
          </div>
        {/if}
        {#if stop.trap}<Trap {cb} trap={stop.trap} onshow={show} />{/if}
        {#if !locked}<Refs {cb} {stop} {now} onshow={show} />{/if}
        {#if stop.idea}
          {@const idea = stop.idea}
          <aside class="rust">
            <h2>{idea.author === "graph" ? `${idea.language} in this code` : `A ${idea.language} lesson`}: {idea.title}</h2>
            <p><Prose text={idea.text} /></p>
            {#if idea.at}<button type="button" class="link" onclick={() => show(idea.at!)}>See it on line {idea.at.span?.start}</button>{/if}
          </aside>
        {/if}
      {/if}
      {#if stop.comparison}
        <p class="ontrail"><Stones done={3} total={5} s={22} /><span><strong>On the trail.</strong> {stop.comparison}</span></p>
      {/if}
      {#if depth === "overview"}
        <p class="small">Overview tells one sentence per stop. Choose Learn for the whole lesson and its question.</p>
      {:else}
        {#key stop.id}
          {#if stop.question}<Question {cb} {stop} onshow={show} />{/if}
          {#if !locked}<Ask {cb} {chapter} {stop} onshow={show} />{/if}
        {/key}
        {#if chapter.author === "graph"}<p class="small made">Made from the graph, with no agent. An agent would add the reasons.</p>{/if}
      {/if}
    </div>
    <footer>
      <button type="button" class="ghost" disabled={!!other && at === 0} onclick={back}><Icon n="left" />Back</button>
      <button type="button" class="btn nextbtn" onclick={next}
        ><span>{#if other && at === row.length - 1}Back to the trail{:else}Next<small><Prose text={nextName} /></small>{/if}</span><Icon n="right" /></button
      >
    </footer>
  </article>
</div>
