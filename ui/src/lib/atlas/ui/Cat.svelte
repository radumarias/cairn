<script lang="ts">
  import { categoryName, type Category } from "../labels";
  import Dot from "./Dot.svelte";
  let { category }: { category: Category } = $props();
</script>

<span class="cat"><Dot {category} />{categoryName(category)}</span>
