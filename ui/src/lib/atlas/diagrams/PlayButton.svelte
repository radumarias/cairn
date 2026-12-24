<script lang="ts">
  import Icon from "../ui/Icon.svelte";
  import type { Play } from "./play.svelte";
  let { play }: { play: Play } = $props();
</script>

<button type="button" class="ghost play" class:on={play.on} aria-pressed={play.on} onclick={() => play.toggle()}><Icon n={play.on ? "pause" : "play"} s={14} /><span>{play.on ? "Pause" : "Play"}</span></button>
