<script lang="ts">
  import type { FormsData } from "../data";
  let { who }: { who: FormsData["who"] } = $props();
</script>

<p class="legend"><i class="k w-g"></i>{who.first}<i class="k w-c"></i>{who.second}<i class="k w-b"></i>both<i class="k t-id"></i>the id<i class="k t-ln"></i>the lines</p>
