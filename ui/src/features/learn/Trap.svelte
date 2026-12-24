<script lang="ts">
  import type { Schemas } from "../../api/client";
  import type { Codebase, Place } from "../../lib/atlas/codebase";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import Prose from "../../lib/atlas/ui/Prose.svelte";

  /** What is easy to get wrong, and what is right. */
  interface Props {
    cb: Codebase;
    trap: Schemas["Trap"];
    onshow: (place: Place) => void;
    heading?: boolean;
  }
  let { cb, trap, onshow, heading = true }: Props = $props();
</script>

<aside class="trap">
  {#if heading}<h2><Icon n="warn" />Easy to get wrong</h2>{/if}
  <p class="said">“<Prose text={trap.said} />”</p>
  <p><Prose text={trap.right} /></p>
  <button type="button" class="link" onclick={() => onshow(trap.at)}><code>{cb.spot(trap.at)}</code></button>
</aside>
