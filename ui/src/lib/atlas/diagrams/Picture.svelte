<script lang="ts">
  import { tick } from "svelte";
  import type { Schemas } from "../../../api/client";
  import type { Codebase, Stop } from "../codebase";
  import { paintLamp } from "../lamp.svelte";
  import { plural } from "../labels";
  import { fitHeld, heldBy } from "./packages";
  import { arrowBetween, boxHeight, slimHeight, stopOfBox } from "./picture";
  import { bringIntoView } from "./scroll";

  /** The big picture: boxes that rest on each other, with the packages in them. A box leads to the stop that is about it. */
  interface Props {
    cb: Codebase;
    picture: Schemas["Picture"];
    stops: readonly Stop[];
    at: number;
    read: ReadonlySet<string>;
    onstop: (index: number) => void;
  }
  let { cb, picture, stops, at, read, onstop }: Props = $props();

  let el = $state<HTMLElement>();
  let w = $state(0);
  let h = $state(0);

  /** The boxes of this stop, its own first. */
  const mine = $derived(stops[at]?.boxes ?? []);
  const main = $derived(mine[0]);

  const COLUMNS = 6;
  const rows = $derived(1 + Math.max(0, ...picture.boxes.map((b) => b.row)));
  const slim = $derived(w < 560);
  const pad = $derived(slim ? 10 : 26);
  const gap = $derived(slim ? 6 : h < 560 ? 8 : 12);
  const plain = $derived(Math.max(slim ? 40 : 50, Math.min(76, (h - 34 - gap * (rows - 1)) / rows)));
  const unit = $derived((w - 2 * pad) / COLUMNS);

  const widthOf = (b: { width: number }) => b.width * unit - 8;
  const said = (b: { width: number; summary: string }) => (!slim && widthOf(b) > 128 ? b.summary : "");

  /** The packages or folders in each box: all of them in the box of the stop, a few lines in the others. */
  const held = $derived(heldBy(cb.files, picture.boxes));
  const names = $derived(new Map(picture.boxes.map((b) => [b.id, fitHeld(slim ? [] : held.get(b.id)!, widthOf(b) - 28, b.id === main ? Infinity : 4)])));
  const heights = $derived.by(() => {
    const most = Array.from({ length: rows }, () => plain);
    for (const b of picture.boxes) {
      const need = slim ? slimHeight(b.title, widthOf(b)) : boxHeight(b.title, said(b), widthOf(b), names.get(b.id)!.lines);
      most[b.row] = Math.max(most[b.row]!, need);
    }
    return most;
  });
  const row = $derived((r: number) => heights[r] ?? plain);
  const whole = $derived(heights.reduce((sum, n) => sum + n + gap, -gap));
  const top = $derived(Math.max(14, (h - whole) / 2));
  const y = $derived((r: number) => heights.slice(0, r).reduce((sum, n) => sum + n + gap, top));
  const tall = $derived(Math.max(h, top + whole + gap + 6));
  const holds = (id: string) => held.get(id)!.map((p) => p.name).join(", ");

  const byId = $derived(new Map(picture.boxes.map((b) => [b.id, b])));
  const lit = $derived(new Set(main === "*" ? byId.keys() : mine));
  const stopOf = (id: string) => stopOfBox(stops, id);

  const arrows = $derived(
    picture.arrows.flatMap(({ from, to }) => {
      const a = byId.get(from);
      const b = byId.get(to);
      if (!a || !b) return [];
      return [{ ...arrowBetween(a, b, { left: pad, unit, row, gap, y }), on: lit.has(from) && lit.has(to) }];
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
    const to = from + row(b.row);
    void tick().then(() => el && bringIntoView(el, from, to));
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
        <div class="zone" style:left="{pad - 8}px" style:width="{COLUMNS * unit + 16}px" style:top="{y(z.from_row) - gap / 2 - 1}px" style:height="{y(z.to_row) + row(z.to_row) + gap - y(z.from_row)}px"></div>
      {/if}
      <svg class="wires" width={w} height={tall} aria-hidden="true">
        {#each arrows as a, i (i)}
          <g class:on={a.on}><path d={a.d} /><path class="tipp" d={a.tip} /></g>
        {/each}
      </svg>
      {#each picture.boxes as b (b.id)}
        {@const i = stopOf(b.id)}
        {@const bw = widthOf(b)}
        {@const inside = names.get(b.id)!}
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
          style:height="{row(b.row)}px"
          disabled={i < 0}
          title={inside.more ? holds(b.id) : undefined}
          aria-label="{b.title}. {b.summary}.{holds(b.id) ? ` Holds ${holds(b.id)}.` : ''}{i >= 0 ? ` Stop ${i + 1}.` : ''}"
          onclick={() => onstop(i)}
          ><strong>{b.title}</strong>{#if said(b)}<span>{b.summary}</span>{/if}{#if inside.lines}<span class="held">{#each inside.shown as p (p.path)}<i title="{p.path}: {plural(p.files, 'file')}">{p.name}</i>{/each}{#if inside.more}<i class="more">+{inside.more}</i>{/if}</span>{/if}{#if i >= 0}<em class:done={read.has(stops[i]!.id)}>{i + 1}</em>{/if}</button
        >
      {/each}
      {#if picture.zone && free}
        <p class="zonelabel" style:top="{y(picture.zone.to_row) + 8}px" style:left="{pad + free.from * unit + 10}px" style:width="{Math.min(2, free.width) * unit}px">{picture.zone.label}</p>
      {/if}
    </div>
  {/if}
</div>
