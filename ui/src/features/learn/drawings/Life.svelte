<script lang="ts">
  import type { LifeData, LifeMove } from "./data";
  import Head from "./Head.svelte";
  import { bend, openMoves, placeStates } from "./life";
  import type { DrawingProps } from ".";

  /** The life of one thing: its states, and the moves that are open from where it stands now. */
  let { drawing, onshow }: DrawingProps = $props();
  const d = $derived(drawing.data as LifeData);
  const states = $derived(new Map(d.states.map((s) => [s.id, s])));

  /** Every move so far. */
  let moves = $state.raw<LifeMove[]>([]);
  const last = $derived(moves.at(-1));
  const now = $derived(last?.to ?? d.start);
  const open = $derived(openMoves(d.moves, now, [d.start, ...moves.map((m) => m.to)]));
  const text = $derived(last ? `${last.said}. ${states.get(now)?.text ?? ""}.` : d.text);

  let w = $state(0);
  let room = $state(0);
  const h = $derived(Math.max(250, Math.min(360, room)));
  const m = $derived(placeStates(d.states, w, h));
  /** In between: a state that something can fail in. */
  const passing = $derived(new Set(d.moves.filter((q) => q.fails).map((q) => q.from)));
</script>

<Head title={d.title} {text} />
<div class="life2" bind:clientWidth={w} bind:clientHeight={room} style:min-height="250px">
  {#if w > 0}
    <svg width={w} height={h} aria-hidden="true">
      {#each d.moves as q, i (i)}
        {@const arrow = bend(m, q.from, q.to, w < 560)}
        {#if arrow}
          <g class:can={open.includes(q)} class:was={!open.includes(q) && last === q} class:fail={q.fails}><path d={arrow.d} /><path d={arrow.tip} /></g>
        {/if}
      {/each}
    </svg>
    {#each d.states as s (s.id)}
      {@const [x, y] = m.at.get(s.id) ?? [0, 0]}
      <div class="state" class:writing={passing.has(s.id)} class:stale={s.id === "stale"} class:now={s.id === now} aria-current={s.id === now ? "true" : undefined} style:left="{x}px" style:top="{y}px" style:width="{m.w}px" style:height="{m.h}px"><strong>{s.title}</strong><span>{s.text}</span></div>
    {/each}
  {/if}
</div>
<div class="ctl acts2">
  {#each open as q (q.label)}<button type="button" class="btn" onclick={() => (moves = [...moves, q])}>{q.label}</button>{/each}
  {#if moves.length}<button type="button" class="ghost" onclick={() => (moves = [])}>Start over</button>{/if}
</div>
{#if moves.length}
  <ol class="log">
    {#each moves.slice(-4) as q, i (moves.length - Math.min(4, moves.length) + i)}
      <li>{q.said}: <strong>{states.get(q.to)?.title.toLowerCase()}</strong> {#if q.at}{@const at = q.at}<button type="button" class="link" onclick={() => onshow(at)}>see the line</button>{/if}</li>
    {/each}
  </ol>
{/if}
