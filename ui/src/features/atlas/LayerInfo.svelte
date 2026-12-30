<script lang="ts">
  import type { Codebase, Layer } from "../../lib/atlas/codebase";
  import { explore } from "../../lib/atlas/explore.svelte";
  import { plural } from "../../lib/atlas/labels";
  import type { Shown } from "../../lib/atlas/links";
  import { layerUses } from "./atlas";
  import Bars from "./Bars.svelte";

  let { cb, shown, layer }: { cb: Codebase; shown: Shown; layer: Layer } = $props();

  const others = $derived(layerUses(cb, shown, layer.i));
  const top = $derived(
    layer.files
      .filter((f) => shown.file[f.i])
      .map((file) => ({ file, n: shown.used[file.i]!.size }))
      .sort((a, b) => b.n - a.n || b.file.lines - a.file.lines)
      .slice(0, 8)
      .map((x) => ({ ...x, text: x.n ? `used by ${x.n.toLocaleString("en")}` : plural(x.file.lines, "line") })),
  );
</script>

{#snippet rows(list: [layer: number, n: number][], title: string, none: string, mark: "uses" | "used")}
  <section class="links">
    <h2><i class="k {mark}"></i>{list.length ? title : none}</h2>
    {#if list.length}
      <ul>
        {#each list as [i, n] (i)}
          <li>
            <button type="button" onclick={() => explore.layer(i)}>{cb.layers[i]!.title}</button>
            <button
              type="button"
              class="link at"
              title="Show only the links between these two"
              onclick={() => {
                explore.pair = i;
                explore.code = null;
              }}>{plural(n, "link")}</button
            >
          </li>
        {/each}
      </ul>
    {/if}
  </section>
{/snippet}

<p class="meta"><span>Layer</span></p>
<h1>{layer.title}</h1>
{#if layer.summary}<p>{layer.summary}</p>{/if}
<p class="small">{plural(layer.files.length, "file")}. Click a number to see only those links on the map.</p>
{@render rows(others.uses, "It uses", "No link to another layer", "uses")}
{@render rows(others.used, "Used by", "No link from another layer", "used")}
{#if top.length}
  <section>
    <h2>Main files</h2>
    <Bars list={top} />
  </section>
{/if}
