<script lang="ts">
  import type { Codebase } from "../../lib/atlas/codebase";
  import { explore } from "../../lib/atlas/explore.svelte";
  import { plural, type Category } from "../../lib/atlas/labels";
  import { only, toggled, type Facet, type FacetId, type Shown } from "../../lib/atlas/links";
  import Dot from "../../lib/atlas/ui/Dot.svelte";

  /** The filter panel. Its groups and rows come from the codebase: what it does not have is not listed. */
  let { cb, facets, shown }: { cb: Codebase; facets: Facet[]; shown: Shown } = $props();

  const NOTE: Partial<Record<FacetId, string>> = {
    kind: "Keeps files that hold one of the ticked kinds.",
    relation: "Lines show when a file, a layer or a path is selected.",
    level: "Worked out from branches and length.",
    age: "From the git history.",
  };
</script>

<header>
  <h2>Filter</h2>
  <p>Ticked means shown. The list holds what {cb.name} has, and nothing else.</p>
</header>
<div class="fgroups">
  {#each facets as g (g.id)}
    {@const off = explore.hidden[g.id]}
    <div class="fgroup" role="group" aria-label={g.title}>
      <div class="fhead">
        <h3>{g.title}</h3>
        {#if off?.size}<button type="button" class="link" aria-label="All: {g.title}" onclick={() => (explore.hidden = { ...explore.hidden, [g.id]: undefined })}>All</button>{/if}
      </div>
      {#if NOTE[g.id]}<p class="small">{NOTE[g.id]}</p>{/if}
      {#each g.values as v (v.value)}
        <div class="frow">
          <label
            ><input type="checkbox" checked={!off?.has(v.value)} onchange={() => (explore.hidden = toggled(explore.hidden, g.id, v.value))} />{#if g.id === "category"}<Dot category={v.value as Category} />{/if}<span
              >{v.title}</span
            ><b>{v.count.toLocaleString("en")}</b></label
          >
          <button type="button" class="link only" aria-label="Only {v.title}" onclick={() => (explore.hidden = only(explore.hidden, g, v.value))}>only</button>
        </div>
      {/each}
    </div>
  {/each}
</div>
<footer aria-live="polite">
  <p>
    <b>{shown.files.toLocaleString("en")}</b> of {plural(cb.files.length, "file")}, <b>{shown.symbols.toLocaleString("en")}</b> of {plural(cb.symbols.length, "symbol")},
    <b>{shown.links.toLocaleString("en")}</b> of {plural(cb.links.length, "link")}
  </p>
  <button type="button" class="btn" disabled={!shown.hidden} onclick={() => (explore.hidden = {})}>Show everything</button>
</footer>
