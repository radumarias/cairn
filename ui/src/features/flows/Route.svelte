<script lang="ts">
  import { parseAddress } from "../../lib/atlas/address";
  import Loaded from "../../lib/atlas/ui/Loaded.svelte";
  import Flows from "./Flows.svelte";
  import None from "./None.svelte";

  const here = () => {
    const p = parseAddress(location.hash);
    return p?.page === "flows" ? p : null;
  };
  let page = $state.raw(here() ?? { id: null, step: 0 });
  let root = $state<HTMLElement>();

  function onhashchange() {
    const to = here();
    // Another view is about to take the place of this one.
    if (!to) return;
    if (to.id !== page.id) root?.closest(".ws-canvas")?.scrollTo?.(0, 0);
    page = to;
  }
</script>

<svelte:window {onhashchange} />

<div class="whole" bind:this={root}>
  <Loaded page="flows">
    {#snippet children(cb)}
      {@const flow = cb.flow(page.id) ?? cb.trail.flows[0]}
      {#if flow}{#key flow.id}<Flows {cb} {flow} step={page.step} />{/key}{:else}<None {cb} />{/if}
    {/snippet}
  </Loaded>
</div>

<style>
  .whole { display: contents; }
</style>
