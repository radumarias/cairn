<script lang="ts">
  // The toolbar's Progress switch for the card canvas: read, unread and stale
  // marks from `progressCanvasOverlay`, kept current by `progressMode`.
  import { live } from "../../lib/live";
  import { progressMode } from "./canvas-mode.svelte";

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
  .tool[data-error] { border-color: var(--warn); color: var(--warn); }
</style>
