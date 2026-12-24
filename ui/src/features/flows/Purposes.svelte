<script lang="ts">
  import { flowHref } from "../../lib/atlas/address";
  import type { Codebase, Place } from "../../lib/atlas/codebase";
  import { plural } from "../../lib/atlas/labels";
  import Prose from "../../lib/atlas/ui/Prose.svelte";
  import { stepsFor } from "./flows";

  /**
   * The jobs the program does, each with the rule that holds in it, its code and its steps.
   * `onusual`: a step is about to be shown, which is one of the usual way of this flow.
   */
  interface Props {
    cb: Codebase;
    now: string | null;
    onopen: (place: Place) => void;
    onusual: (flow: string) => void;
  }
  let { cb, now, onopen, onusual }: Props = $props();
  const FIRST = 5;
</script>

<section>
  <h2>The jobs behind them</h2>
  <p>{cb.name} does {plural(cb.trail.purposes.length, "job")}. Each step above belongs to one of them.</p>
  <div class="domains">
    {#each cb.trail.purposes as p (p.id)}
      {@const steps = stepsFor(cb, p.id)}
      <article class:on={p.id === now}>
        <h3>{p.title}</h3>
        <p><Prose text={p.summary} /></p>
        {#if p.rule}<p class="rule"><Prose text={p.rule} /></p>{/if}
        {#if p.code.length}
          <p class="things">{#each p.code as place, i (i)}<button type="button" class="link" onclick={() => onopen(place)}><code>{cb.symbol(place.node)?.name ?? cb.label(place)}</code></button>{/each}</p>
        {/if}
        {#if steps.length}
          <ul class="plain">
            {#each steps.slice(0, FIRST) as s (`${s.flow.id} ${s.at}`)}
              <li><a href={flowHref(s.flow.id, s.at)} onclick={() => onusual(s.flow.id)}><strong><Prose text={s.step.title} /></strong><span>{s.flow.title}</span></a></li>
            {/each}
          </ul>
          {#if steps.length > FIRST}<p class="small">and {plural(steps.length - FIRST, "more step")}</p>{/if}
        {/if}
      </article>
    {/each}
  </div>
</section>
