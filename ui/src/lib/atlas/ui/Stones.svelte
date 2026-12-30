<script lang="ts">
  /** A small pile of stones that grows with progress: five stones, the bottom one first. */
  let { done, total, s = 28 }: { done: number; total: number; s?: number } = $props();
  const STONES = [
    [12, 20.6, 8.8, 2.5],
    [12.4, 16, 7, 2.3],
    [11.7, 11.8, 5.3, 2.05],
    [12.3, 8, 3.8, 1.75],
    [12, 4.8, 2.3, 1.35],
  ] as const;
  const up = $derived(total ? (done >= total ? 5 : Math.floor((done / total) * 4.999)) : 0);
  const begun = $derived(done > 0 && up === 0);
</script>

<svg class="stones" width={s} height={s} viewBox="0 0 24 24" aria-hidden="true">
  {#each STONES as [cx, cy, rx, ry], i (i)}<ellipse {cx} {cy} {rx} {ry} class={i < up ? "on" : i === 0 && begun ? "half" : ""} />{/each}
</svg>
