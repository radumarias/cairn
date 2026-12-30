<script lang="ts">
  import Loaded from "../../lib/atlas/ui/Loaded.svelte";
  import Explore from "./Explore.svelte";
</script>

<Loaded page="explore">
  {#snippet children(cb)}<Explore {cb} />{/snippet}
</Loaded>
