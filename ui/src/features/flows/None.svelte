<script lang="ts">
  import { atlasHref } from "../../lib/atlas/address";
  import type { Codebase } from "../../lib/atlas/codebase";
  import Icon from "../../lib/atlas/ui/Icon.svelte";

  /** In the place of the flows, when there are none: why, and what would make one. */
  let { cb }: { cb: Codebase } = $props();
</script>

<div class="page flows">
  <header>
    <h1>What happens when…</h1>
    <p class="lead">There is no flow to show for {cb.name} yet.</p>
  </header>
  <section>
    <h2>Where a flow comes from</h2>
    <p>Cairn makes one from the graph when it finds a chain of calls, two at least, that begins where the program starts. It has found none here. That is usual for a library, and for a codebase whose calls graphify cannot follow.</p>
    <p>A flow can also be written down: a file in <code>.cairn/trail/</code> holds its steps, and Cairn checks each of them against the code. <code>cairn trail write</code> has your own agent write one, with the chapters of a trail.</p>
  </section>
  <p><a class="btn" href={atlasHref}>Explore the map<Icon n="right" /></a></p>
</div>
