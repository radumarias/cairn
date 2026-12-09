<script lang="ts">
  import { live } from "../../lib/live";
  import { diffMode } from "./diff.svelte";

  // Ask again after every live refresh while the mode is on. A refresh that leaves
  // the graph's nodes alone (a doc or config file edited) keeps `version` but still
  // ends in `updated`, and the files on disk have changed all the same.
  let seen = live.version;
  let status = live.status;
  $effect(() => {
    const v = live.version;
    const s = live.status;
    const refreshed = v !== seen || (s === "updated" && status !== "updated");
    seen = v;
    status = s;
    if (refreshed && diffMode.on) void diffMode.load();
  });
</script>

<button type="button" class="diff" aria-pressed={diffMode.on} onclick={() => diffMode.toggle()} title="Mark what changed since the merge base with the default branch, uncommitted edits included">
  Diff {diffMode.on ? "on" : "off"}
</button>

<style>
  .diff { font-size: var(--text-sm); padding: 0.25rem 0.7rem; }
  .diff[aria-pressed="true"] { background: var(--danger-soft); border-color: var(--danger); color: var(--danger); }
</style>
