<script lang="ts">
  import { ICONS, type IconName } from "./icons";
  let { n, s = 16 }: { n: IconName; s?: number } = $props();
</script>

<svg class="i" width={s} height={s} viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={ICONS[n]} /></svg>
