<script lang="ts">
  import { flowHref } from "../../lib/atlas/address";
  import type { Codebase, Place, TrailFlow, TrailStep } from "../../lib/atlas/codebase";
  import { phaseOf } from "../../lib/atlas/diagrams/flow";
  import Prose from "../../lib/atlas/ui/Prose.svelte";
  import { whoOf } from "./flows";

  /** Every step of a flow as a table. A way can go through one step twice. */
  interface Props {
    cb: Codebase;
    flow: TrailFlow;
    steps: readonly TrailStep[];
    at: number;
    onopen: (step: number, place: Place) => void;
  }
  let { cb, flow, steps, at, onopen }: Props = $props();
</script>

<section>
  <h2>Every step</h2>
  <div class="tablewrap">
    <table>
      <thead>
        <tr><th scope="col">Step</th><th scope="col">What happens</th><th scope="col">Who</th><th scope="col">Where</th></tr>
      </thead>
      <tbody>
        {#each steps as s, i (i)}
          {@const phase = phaseOf(flow, s.id)}
          {#if phase && phase !== phaseOf(flow, steps[i - 1]?.id)}<tr class="tpart"><th colspan="4" scope="colgroup">{phase.title}</th></tr>{/if}
          <tr class:on={i === at}>
            <td>{i + 1}</td>
            <td><a href={flowHref(flow.id, i)}><Prose text={s.title} /></a></td>
            <td>{whoOf(flow, s)}</td>
            <td>{#if s.at}{@const place = s.at}<button type="button" class="link" onclick={() => onopen(i, place)}>{cb.exactSpot(place)}</button>{/if}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
</section>
