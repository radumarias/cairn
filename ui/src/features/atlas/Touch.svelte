<script lang="ts">
  import { explore } from "../../lib/atlas/explore.svelte";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
</script>

<button type="button" class="ghost" class:on={explore.reaching} aria-pressed={explore.reaching} onclick={() => (explore.reaching = !explore.reaching)}
  ><Icon n="target" /><span>{explore.reaching ? "Stop showing" : "What would a change touch?"}</span></button
>
