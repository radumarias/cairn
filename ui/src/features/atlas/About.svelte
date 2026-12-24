<script lang="ts">
  import { stopHref } from "../../lib/atlas/address";
  import { type Codebase } from "../../lib/atlas/codebase";
  import { explore } from "../../lib/atlas/explore.svelte";
  import { plural } from "../../lib/atlas/labels";
  import type { Shown } from "../../lib/atlas/links";
  import { progress } from "../../lib/atlas/progress.svelte";
  import FileName from "../../lib/atlas/ui/FileName.svelte";
  import Prose from "../../lib/atlas/ui/Prose.svelte";
  import Bars from "./Bars.svelte";

  /** The codebase as a whole, while nothing is selected. */
  let { cb, shown }: { cb: Codebase; shown: Shown } = $props();

  const starts = $derived(cb.entryPoints.flatMap((i) => cb.symbols[i] ?? []).slice(0, 6));
  const used = $derived(
    cb.files
      .filter((f) => shown.file[f.i] && f.category === "code" && shown.used[f.i]!.size)
      .map((file) => ({ file, n: shown.used[file.i]!.size, text: String(shown.used[file.i]!.size) }))
      .sort((a, b) => b.n - a.n)
      .slice(0, 6),
  );
  const latest = $derived(
    cb.files
      .filter((f) => shown.file[f.i] && f.changed !== null)
      .sort((a, b) => a.changed! - b.changed! || b.lines - a.lines)
      .slice(0, 5),
  );
  const last = $derived(progress.last !== null && cb.stops.has(progress.last) ? progress.last : cb.main[0]?.stops[0]?.id);
  const stops = $derived(cb.main.reduce((n, c) => n + c.stops.length, 0));
</script>

<h1>{cb.name}</h1>
{#if cb.trail.blurb}<p><Prose text={cb.trail.blurb} /></p>{/if}
<dl class="nums">
  <div><dd>{shown.files.toLocaleString("en")}</dd><dt>files</dt></div>
  <div><dd>{shown.symbols.toLocaleString("en")}</dd><dt>symbols</dt></div>
  <div><dd>{shown.links.toLocaleString("en")}</dd><dt>links</dt></div>
</dl>
{#if starts.length || last}
  <section>
    <h2>Where it starts</h2>
    <ul class="plain">
      {#each starts as s (s.i)}
        <li>
          <button type="button" onclick={() => explore.symbol(cb, s, { open: true })}><strong class="mono">{s.full}</strong><span>{cb.files[s.file]!.short}</span></button>
        </li>
      {/each}
      {#if last}<li><a href={stopHref(last)}><strong>The trail</strong><span>{plural(stops, "stop")}</span></a></li>{/if}
    </ul>
  </section>
{/if}
{#if used.length}
  <section>
    <h2>Used by the most files</h2>
    <Bars list={used} />
  </section>
{/if}
{#if latest.length}
  <section>
    <h2>Changed last</h2>
    <ul class="plain">
      {#each latest as f (f.i)}
        <li>
          <button type="button" onclick={() => explore.file(f)}><strong class="mono"><FileName {f} /></strong><span>{f.changed === 0 ? "latest day" : `${plural(f.changed!, "day")} before`}</span></button>
        </li>
      {/each}
    </ul>
  </section>
{/if}
<p class="small">Click a file, a layer title or a chip. Drag to move, scroll to zoom.</p>
