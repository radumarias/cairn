<script lang="ts">
  import { tick } from "svelte";
  import type { Schemas } from "../../../api/client";
  import type { Stop } from "../codebase";
  import { calm } from "../keys";
  import { paintLamp } from "../lamp.svelte";
  import { stopOfBox } from "./picture";

  /** The big picture: boxes that rest on each other. A box leads to the stop that is about it. */
  interface Props {
    picture: Schemas["Picture"];
    stops: readonly Stop[];
    at: number;
    read: ReadonlySet<string>;
    onstop: (index: number) => void;
  }
  let { picture, stops, at, read, onstop }: Props = $props();

  let el = $state<HTMLElement>();
  let w = $state(0);
  let h = $state(0);

  const COLUMNS = 6;
  const rows = $derived(1 + Math.max(0, ...picture.boxes.map((b) => b.row)));
  const slim = $derived(w < 560);
  const pad = $derived(slim ? 10 : 26);
  const gap = $derived(slim ? 6 : h < 560 ? 8 : 12);
  const row = $derived(Math.max(slim ? 40 : 50, Math.min(76, (h - 34 - gap * (rows - 1)) / rows)));
  const unit = $derived((w - 2 * pad) / COLUMNS);
  const top = $derived(Math.max(14, (h - rows * row - (rows - 1) * gap) / 2));
  const y = $derived((r: number) => top + r * (row + gap));
  const tall = $derived(Math.max(h, top + rows * (row + gap) + 6));

  const byId = $derived(new Map(picture.boxes.map((b) => [b.id, b])));
  /** The boxes of this stop, its own first. */
  const mine = $derived(stops[at]?.boxes ?? []);
  const main = $derived(mine[0]);
  const lit = $derived(new Set(main === "*" ? byId.keys() : mine));
  const stopOf = (id: string) => stopOfBox(stops, id);

  const arrows = $derived(
    picture.arrows.flatMap(({ from, to }) => {
      const a = byId.get(from);
      const b = byId.get(to);
      if (!a || !b) return [];
      const left = Math.max(a.column, b.column);
      const right = Math.min(a.column + a.width, b.column + b.width);
      return [{ x: pad + ((left + right) / 2) * unit, y0: y(a.row) + row, y1: y(b.row), on: lit.has(from) && lit.has(to) }];
    }),
  );

  /** The widest free place in the last row of the zone, where its name goes. */
  const free = $derived.by(() => {
    if (!picture.zone) return null;
    const taken = picture.boxes.filter((b) => b.row === picture.zone!.to_row).sort((a, b) => a.column - b.column);
    let best = { from: 0, width: 0 };
    let from = 0;
    for (const b of [...taken, { column: COLUMNS, width: 0 }]) {
      if (b.column - from > best.width) best = { from, width: b.column - from };
      from = Math.max(from, b.column + b.width);
    }
    return best.width >= 1 ? best : null;
  });

  // The box of the stop comes into view, once there is a drawing to scroll.
  $effect(() => {
    const b = main === undefined ? undefined : byId.get(main);
    if (!b || !h || tall <= h) return;
    const from = y(b.row);
    const to = from + row;
    const top = from - (h - row) / 2;
    void tick().then(() => {
      if (el && (from < el.scrollTop + 4 || to > el.scrollTop + el.clientHeight - 4)) el.scrollTo({ top, behavior: calm() ? "auto" : "smooth" });
    });
  });
  $effect(() => {
    void [w, picture];
    paintLamp();
  });
</script>

<div class="dia pic" class:slim bind:this={el} bind:clientWidth={w} bind:clientHeight={h}>
  {#if w}
    <div class="canvas" style:height="{tall}px">
      {#if picture.zone}
        {@const z = picture.zone}
        <div class="zone" style:left="{pad - 8}px" style:width="{COLUMNS * unit + 16}px" style:top="{y(z.from_row) - gap / 2 - 1}px" style:height="{(z.to_row - z.from_row + 1) * (row + gap)}px"></div>
      {/if}
      <svg class="wires" width={w} height={tall} aria-hidden="true">
        {#each arrows as a, i (i)}
          <g class:on={a.on}><path d="M{a.x} {a.y0}V{a.y1 - 2}" /><path class="tipp" d="M{a.x - 5} {a.y1 - 8}l5 6 5-6" /></g>
        {/each}
      </svg>
      {#each picture.boxes as b (b.id)}
        {@const i = stopOf(b.id)}
        {@const bw = b.width * unit - 8}
        <button
          type="button"
          class="box"
          class:lit={lit.has(b.id)}
          class:main={main === b.id}
          class:ext={b.outside}
          class:tight={!slim && bw < 160}
          class:brief={bw < 220}
          data-k={b.id}
          style:left="{pad + b.column * unit + 4}px"
          style:top="{y(b.row)}px"
          style:width="{bw}px"
          style:height="{row}px"
          disabled={i < 0}
          aria-label="{b.title}. {b.summary}.{i >= 0 ? ` Stop ${i + 1}.` : ''}"
          onclick={() => onstop(i)}
          ><strong>{b.title}</strong>{#if !slim && bw > 128}<span>{b.summary}</span>{/if}{#if i >= 0}<em class:done={read.has(stops[i]!.id)}>{i + 1}</em>{/if}</button
        >
      {/each}
      {#if picture.zone && free}
        <p class="zonelabel" style:top="{y(picture.zone.to_row) + 8}px" style:left="{pad + free.from * unit + 10}px" style:width="{Math.min(2, free.width) * unit}px">{picture.zone.label}</p>
      {/if}
    </div>
  {/if}
</div>
