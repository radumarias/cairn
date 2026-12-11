<script lang="ts">
  // The toolbar's Progress switch for the card canvas: read, unread and stale
  // marks from `progressCanvasOverlay`, kept current by `progressMode`.
  import { onMount } from "svelte";
  import { live } from "../../lib/live";
  import { progressMode } from "./canvas-mode.svelte";

  // The switch is shown on Explore only, but the marks stay on across views:
  // coming back, read progress again, since a refresh or a step may have happened meanwhile.
  onMount(() => {
    if (progressMode.on) void progressMode.load();
  });

  // A live refresh can turn read lessons stale: read progress again after one.
  let seen = live.version;
  let status = live.status;
  $effect(() => {
    const v = live.version;
    const s = live.status;
    const refreshed = v !== seen || (s === "updated" && status !== "updated");
    seen = v;
    status = s;
    if (refreshed && progressMode.on) void progressMode.load();
  });

  const title = $derived(
    progressMode.error
      ? `Progress could not be read: ${progressMode.error}`
      : "Mark the cards you have read in a path, those not read yet, and those whose code changed since",
  );
</script>

<button type="button" class="tool" aria-pressed={progressMode.on} {title} data-error={progressMode.error ? "" : undefined} onclick={() => progressMode.toggle()}>
  <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3 8.5l3 3 7-7" /></svg>
  <span class="lbl">Progress</span>
</button>

<style>
  /* Above the toolbar's pressed style, which would otherwise hide the failure. */
  :global(.tools) .tool[data-error][aria-pressed] { border-color: var(--warn); color: var(--warn); background: var(--warn-soft); }
</style>
