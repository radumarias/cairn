<script lang="ts">
  import type { BarsData } from "../data";
  let { who }: { who: BarsData["who"] } = $props();
</script>

<p class="legend"><i class="k uses"></i>{who.other}<i class="k l3"></i>{who.own}<i class="k bgk"></i>{who.later}</p>
