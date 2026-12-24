<script lang="ts">
  import { flowHref, go } from "../../lib/atlas/address";
  import type { Codebase, Place, TrailFlow } from "../../lib/atlas/codebase";
  import Flow from "../../lib/atlas/diagrams/Flow.svelte";
  import PlayButton from "../../lib/atlas/diagrams/PlayButton.svelte";
  import Ways from "../../lib/atlas/diagrams/Ways.svelte";
  import { partingOf, phaseOf, stepsOf } from "../../lib/atlas/diagrams/flow";
  import { Play } from "../../lib/atlas/diagrams/play.svelte";
  import { calm } from "../../lib/atlas/keys";
  import { session } from "../../lib/atlas/session.svelte";
  import CodeView from "../../lib/atlas/ui/CodeView.svelte";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import Prose from "../../lib/atlas/ui/Prose.svelte";
  import Seg from "../../lib/atlas/ui/Seg.svelte";
  import { viewKeyBlocked } from "../shortcuts/shortcuts";
  import { askOf, sizeOf, sourceOf, whoOf } from "./flows";
  import Purposes from "./Purposes.svelte";
  import Steps from "./Steps.svelte";

  /** What the program does, step by step between its actors, and the other ways it can go. */
  let { cb, flow, step: wanted }: { cb: Codebase; flow: TrailFlow; step: number } = $props();

  const way = $derived(flow.ways.find((w) => w.id === session.flowWay[flow.id]) ?? flow.ways[0]!);
  const steps = $derived(stepsOf(flow, way.id));
  const at = $derived(Math.min(wanted, steps.length - 1));
  const step = $derived(steps[at]!);
  const phase = $derived(phaseOf(flow, step.id));
  const purpose = $derived(cb.trail.purposes.find((p) => p.id === step.purpose));

  /** The code in the place of the drawing. It goes with the step it was opened at. */
  let asked = $state.raw<{ place: Place; step: number } | null>(null);
  const code = $derived(asked?.step === at ? asked.place : null);
  let stage = $state<HTMLElement>();

  const show = (i: number) => go(flowHref(flow.id, i));
  const play = new Play(
    () => at,
    () => steps.length,
    show,
    1700,
  );
  /** A step the reader chose. */
  function choose(i: number) {
    play.stop();
    asked = null;
    show(i);
  }
  function goWay(id: string) {
    const parting = partingOf(flow, way.id, id);
    session.flowWay[flow.id] = id;
    choose(parting);
  }
  /** The steps of a job are counted in the usual way of their flow, whatever way was chosen here. */
  function usual(id: string) {
    play.stop();
    asked = null;
    session.flowWay[id] = undefined;
  }
  /** The code of a step, or of something further down the page. On a phone the stage can be out of sight. */
  function open(place: Place, i = at) {
    choose(i);
    asked = { place, step: i };
    stage?.scrollIntoView?.({ block: "nearest", behavior: calm() ? "auto" : "smooth" });
  }
  function here() {
    if (step.at) open(step.at);
  }

  function onkeydown(e: KeyboardEvent) {
    if (viewKeyBlocked(e)) return;
    const turn = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (turn && steps[at + turn] && !(e.target instanceof Element && e.target.closest(".codebox"))) {
      e.preventDefault();
      choose(at + turn);
    } else if (e.key === "Escape") asked = null;
  }
</script>

<svelte:window {onkeydown} />

<div class="page flows">
  <header>
    <h1>What happens when…</h1>
    <p class="lead">{sourceOf(cb)}</p>
  </header>
  <nav class="flowlist" aria-label="Flows">
    {#each cb.trail.flows as f (f.id)}
      <a href={flowHref(f.id)} class:on={f === flow} aria-current={f === flow ? "true" : undefined}><strong><Prose text={askOf(f)} /></strong><span>{sizeOf(f)}</span></a>
    {/each}
  </nav>

  <section class="player" aria-label={flow.title}>
    <div class="stage" bind:this={stage}>
      <div class="stagebar">
        <PlayButton {play} />
        {#if flow.ways.length > 1}<Seg small label="How it goes" value={way.id} options={flow.ways.map((w) => ({ value: w.id, title: w.title }))} onchange={goWay} />{/if}
        {#if code}<button type="button" class="ghost" onclick={() => (asked = null)}><Icon n="diagram" /><span>Back to the drawing</span></button>{/if}
      </div>
      {#if way.when.length}
        <p class="when"><span>This way when</span>{#each way.when as t, i (i)}<em>{t}</em>{/each}</p>
      {/if}
      <div class="stagebody">
        {#if code}<CodeView {cb} place={code} onclose={() => (asked = null)} />{:else}<Flow {flow} {steps} {at} onstep={choose} />{/if}
      </div>
    </div>
    <article class="card">
      <header>
        <div class="crumb"><span>Step {at + 1} of {steps.length}{phase ? `: ${phase.title}` : ""}</span></div>
      </header>
      <div class="text">
        <h1><Prose text={step.title} /></h1>
        <p class="who">{whoOf(flow, step)}: <Prose text={step.message} /></p>
        {#each step.body as text, i (i)}<p><Prose {text} onpin={step.at ? here : undefined} /></p>{/each}
        {#each step.deep as text, i (i)}<p class="small"><Prose {text} /></p>{/each}
        {#if step.at}<button type="button" class="link" onclick={here}><Icon n="code" s={14} />{cb.exactSpot(step.at)}</button>{/if}
        {#if purpose}<p class="small">Part of {purpose.title}.</p>{/if}
      </div>
      <footer>
        <button type="button" class="ghost" disabled={at === 0} onclick={() => choose(at - 1)}><Icon n="left" />Back</button>
        <button type="button" class="btn nextbtn" disabled={at === steps.length - 1} onclick={() => choose(at + 1)}><span>Next</span><Icon n="right" /></button>
      </footer>
    </article>
  </section>

  {#if flow.ways.length > 1}
    <section>
      <h2>The ways it can go, side by side</h2>
      <Ways {flow} now={way.id} onpick={goWay} />
    </section>
  {/if}
  <Steps {cb} {flow} {steps} {at} onopen={(i, place) => open(place, i)} />
  {#if cb.trail.purposes.length}<Purposes {cb} now={step.purpose} onopen={(place) => open(place)} onusual={usual} />{/if}
</div>
