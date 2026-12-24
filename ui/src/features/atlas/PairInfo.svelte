<script lang="ts">
  import { lineOf, type Codebase } from "../../lib/atlas/codebase";
  import { explore } from "../../lib/atlas/explore.svelte";
  import { mostOf, plural, relationVerb } from "../../lib/atlas/labels";
  import type { Between } from "../../lib/atlas/links";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import More from "./More.svelte";

  /** Two layers and nothing else: which uses which, how often, and on which lines. */
  let { cb, a, b, two }: { cb: Codebase; a: number; b: number; two: [Between, Between] } = $props();
  const title = (i: number) => cb.layers[i]!.title;
  const MOST = 40;

  function leave() {
    explore.pair = null;
    explore.code = null;
  }
</script>

{#snippet way(w: Between, from: string, to: string, mark: "uses" | "used")}
  <section class="links between">
    <h2><i class="k {mark}"></i>{w.n ? `${from} uses ${to}, ${plural(w.n, "link")}` : `No link from ${from} to ${to}`}</h2>
    {#if w.n}
      <p class="small">{mostOf(w.relations).map(([r, n]) => `${relationVerb(r)} ${n.toLocaleString("en")}`).join(", ")}</p>
      <More list={w.pairs.slice(0, MOST)} first={6} all="Show {Math.min(MOST, w.pairs.length)} of {plural(w.pairs.length, 'pair of files', 'pairs of files')}">
        {#snippet row(p)}
          <li>
            <button type="button" onclick={() => (explore.code = lineOf(cb, cb.fileOf(p.first.from), p.first.line))}
              ><span class="fname">{cb.files[p.x]!.tile}</span><span class="to">to {cb.files[p.y]!.tile}</span></button
            >
            <span class="at">{p.n > 1 || !p.first.line ? plural(p.n, "link") : `line ${p.first.line}`}</span>
          </li>
        {/snippet}
      </More>
    {:else}
      <p class="small">Unless the graph has missed one, you can read, test and change {from} without knowing {to}.</p>
    {/if}
  </section>
{/snippet}

<p class="meta"><button type="button" class="link" onclick={leave}><Icon n="left" s={14} />All links of {title(a)}</button></p>
<h1>{title(a)} and {title(b)}</h1>
{@render way(two[0], title(a), title(b), "uses")}
{@render way(two[1], title(b), title(a), "used")}
