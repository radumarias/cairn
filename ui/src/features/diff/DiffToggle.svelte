<script lang="ts">
  import { live } from "../../lib/live";
  import { diffMode } from "./diff.svelte";

  // A live refresh changes the graph: ask again while the mode is on.
  let seen = live.version;
  $effect(() => {
    const v = live.version;
    if (v !== seen) {
      seen = v;
      if (diffMode.on) void diffMode.load();
    }
  });
</script>

<button type="button" class="diff" aria-pressed={diffMode.on} onclick={() => diffMode.toggle()} title="Mark what changed since the merge base with the default branch, uncommitted edits included">
  Diff {diffMode.on ? "on" : "off"}
</button>

<style>
  .diff { font-size: var(--text-sm); padding: 0.25rem 0.7rem; }
  .diff[aria-pressed="true"] { background: var(--danger-soft); border-color: var(--danger); color: var(--danger); }
</style>
