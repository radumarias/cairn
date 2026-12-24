<script lang="ts">
  import { tick } from "svelte";
  import type { TrailFlow, TrailStep } from "../codebase";
  import { calm } from "../keys";
  import { paintLamp } from "../lamp.svelte";
  import { bare } from "../text";
  import { HEAD, layoutFlow } from "./flow";

  /** A flow: who takes part across the top, and one arrow for each step. Steps to come are only dots until they are reached. */
  interface Props {
    flow: TrailFlow;
    /** The steps of the way that is shown. */
    steps: readonly TrailStep[];
    /** The step that is told now. */
    at: number;
    onstep: (index: number) => void;
    /** Shows every step. */
    all?: boolean;
  }
  let { flow, steps, at, onstep, all = false }: Props = $props();

  let box = $state<HTMLElement>();
  let w = $state(0);
  let h = $state(0);
  const l = $derived(layoutFlow(flow, steps, w, h));
  const full = $derived(Math.max(l.height, h - 2));
  const now = $derived(steps[at]);
  const middle = $derived((actor: string) => (flow.actors.findIndex((a) => a.id === actor) + 0.5) * l.column);
  const busy = $derived(new Set([now?.from, now?.to]));
  const when = (i: number) => (i === at ? "now" : i < at || all ? "past" : "next");

  // The step that is told comes into view, once there is a drawing to scroll.
  $effect(() => {
    const r = l.rows[at];
    if (!r || !w) return;
    const left = l.width > w ? Math.min(middle(r.step.from), middle(r.step.to)) - l.column : undefined;
    void tick().then(() => {
      if (!box) return;
      const top = Math.max(0, r.y - box.clientHeight / 2);
      const hidden = r.y - l.row < box.scrollTop + HEAD || r.y + 2 * l.row > box.scrollTop + box.clientHeight;
      if (left !== undefined || hidden) box.scrollTo({ left, top, behavior: calm() ? "auto" : "smooth" });
    });
  });
  $effect(() => {
    void [l, at];
    paintLamp();
  });

  function spot({ step, y }: { step: TrailStep; y: number }) {
    const a = middle(step.from);
    const b = middle(step.to);
    const need = bare(step.message).length * 7.1 + 40;
    // What an actor does by itself has its words beside the loop.
    if (step.from === step.to) {
      const edge = a + 34 + need > l.width;
      return { edge, left: edge ? a - need - 10 : a + 34, top: y + l.line - 25, width: need };
    }
    const width = Math.max(Math.abs(b - a), need);
    return { edge: false, left: Math.min(Math.max(4, (a + b) / 2 - width / 2), l.width - width - 4), top: y + l.line - 30, width };
  }
</script>

<div class="dia flow" bind:clientWidth={w} bind:clientHeight={h}>
  <!-- The drawing scrolls, so the keyboard must reach it. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div class="scroll" bind:this={box} tabindex="0" role="group" aria-label="Steps of: {bare(flow.title)}">
    {#if w}
      <div class="canvas" style:width="{l.width}px" style:height="{full}px">
        <div class="actors" style:height="{HEAD}px">
          {#each flow.actors as a, i (a.id)}
            <div class="actor" class:on={busy.has(a.id)} data-k={a.id} style:left="{i * l.column + 4}px" style:width="{l.column - 8}px"><span>{a.title}</span></div>
          {/each}
        </div>
        {#each flow.actors as a, i (a.id)}
          <div class="lane" data-k={a.id} style:left="{i * l.column + 4}px" style:width="{l.column - 8}px" style:height="{full - 6}px"></div>
        {/each}
        {#each l.bands as b (b.first)}
          <div class="phase" class:on={at >= b.first && at <= b.last} class:past={at > b.last || (all && at < b.first)} style:top="{b.top}px" style:height="{b.height}px">
            <button type="button" onclick={() => onstep(b.first)}>{b.title}</button>
          </div>
        {/each}
        <svg class="wires" width={l.width} height={full} aria-hidden="true">
          {#each flow.actors as a (a.id)}<path class="life" class:on={busy.has(a.id)} d="M{middle(a.id)} {HEAD}V{full - 8}" />{/each}
          {#each l.rows as r, i (`${i} ${r.step.id}`)}
            {@const y = r.y + l.line}
            {@const a = middle(r.step.from)}
            {@const b = middle(r.step.to)}
            {@const d = b > a ? 1 : -1}
            {#if when(i) !== "next"}
              {#if a === b}
                <g class="msg {when(i)}"><path d="M{a} {y - 15}h26v14h-20" fill="none" /><path class="tipp" d="M{a + 13} {y - 6}l-7 5 7 5" /></g>
              {:else}
                <g class="msg {when(i)}" class:ret={r.step.returns}><path d="M{a} {y}H{b - d * 3}" /><path class="tipp" d="M{b - d * 9} {y - 5}L{b - d * 2} {y}l{-d * 7} 5" /></g>
              {/if}
            {/if}
          {/each}
          {#if now && now.from !== now.to && l.rows[at]}
            {#key now}
              <circle class="bead" cx={middle(now.to)} cy={l.rows[at].y + l.line} r="5" style:--from="{middle(now.from) - middle(now.to)}px" />
            {/key}
          {/if}
        </svg>
        {#each l.rows as r, i (`${i} ${r.step.id}`)}
          {@const s = spot(r)}
          <button
            type="button"
            class="step {when(i)}"
            class:self={r.step.from === r.step.to}
            class:edge={s.edge}
            style:left="{s.left}px"
            style:top="{s.top}px"
            style:width="{s.width}px"
            aria-current={i === at ? "step" : undefined}
            aria-label="Step {i + 1}: {bare(r.step.message)}"
            onclick={() => onstep(i)}><i>{i + 1}</i><span>{when(i) === "next" ? "" : r.step.message}</span></button
          >
        {/each}
      </div>
    {/if}
  </div>
</div>
