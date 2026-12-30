<script lang="ts">
  import type { Category } from "../labels";
  /** The mark of a kind of file, as the map colours it. */
  let { category }: { category: Category } = $props();
</script>

<span class="dot c-{category}" aria-hidden="true"></span>
