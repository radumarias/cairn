<script lang="ts">
  import { stopHref } from "../../lib/atlas/address";
  import type { Codebase } from "../../lib/atlas/codebase";
  import { progress } from "../../lib/atlas/progress.svelte";
  import Stones from "../../lib/atlas/ui/Stones.svelte";
  import { Way, contours } from "./terrain";
  import { entryOf, stateOf } from "./trail";

  /** A path up a hill, with a pile of stones for each chapter. `route`: the stops of the chosen route. */
  let { cb, route }: { cb: Codebase; route: readonly string[] | null } = $props();

  /** The hill has room for so many piles. Further chapters are in the list below it. */
  const MOST_PILES = 26;
  const chapters = $derived(cb.main.slice(0, MOST_PILES));

  let w = $state(0);
  let h = $state(0);
  const lines = $derived(w && h ? contours(w, h) : []);
  const way = $derived(w && h ? new Way(w, h, chapters.length) : null);
  const states = $derived(chapters.map((c) => stateOf(c, progress.read)));
  const walked = $derived(way?.walked(states) ?? 0);
  /** With many chapters their names do not fit on the hill, and the cards below have them. */
  const MOST_NAMES = 9;
  const many = $derived(chapters.length > MOST_NAMES);
  const wide = $derived(w >= 640 && !many);

  /** A name goes under its pile, or over it where the name before is in the way. */
  const over = $derived.by(() => {
    if (!way || !wide) return [];
    const boxes: { x: number; y: number; w: number }[] = [];
    const meets = (a: { x: number; y: number; w: number }) => boxes.some((b) => a.x < b.x + b.w && a.x + a.w > b.x && Math.abs(a.y - b.y) < 22);
    return chapters.map((c, i) => {
      const [x, y] = way.at(way.marks[i]!);
      const width = c.title.length * 7.7 + 12;
      const box = (dy: number) => ({ x: x - width / 2, y: y + dy, w: width });
      const up = meets(box(9)) && !meets(box(-66));
      boxes.push(box(up ? -66 : 9));
      return up;
    });
  });
</script>

<div class="hill" bind:clientWidth={w} bind:clientHeight={h}>
  {#if way}
    <svg width={w} height={h} aria-hidden="true">
      <g class="contour">{#each lines as l, i (i)}<path d={l.d} class={l.major ? "major" : ""} />{/each}</g>
      <path class="way" d={way.d(1)} />
      {#if walked > 0}<path class="walked" d={way.d(walked)} />{/if}
    </svg>
    {#each chapters as c, i (c.id)}
      {@const [x, y] = way.at(way.marks[i]!)}
      {@const s = states[i]!}
      <a
        href={stopHref(entryOf(c, progress.read).id)}
        class="summit"
        class:full={s.done === s.total}
        class:skip={route && !c.stops.some((x) => route.includes(x.id))}
        style:left="{x}px"
        style:top="{y}px"
        title={wide ? undefined : c.title}
        aria-label="Chapter {i + 1}: {c.title}. {s.done} of {s.total} stops read."
        ><Stones done={s.done} total={s.total} s={chapters.length > 2 * MOST_NAMES ? 24 : w < 520 || many ? 34 : 46} /><span class:l={wide && x > w - 90} class:up={over[i]}>{wide ? c.title : i + 1}</span></a
      >
    {/each}
  {/if}
</div>
