<script lang="ts">
  import { onMount } from "svelte";
  import { connect, live } from "./live.svelte";

  onMount(() => (typeof EventSource === "undefined" ? undefined : connect()));
</script>

{#if live.status !== "idle"}
  <div class="notice" class:failed={live.status === "failed"} role={live.status === "failed" ? "alert" : "status"}>
    {#if live.status === "updating"}
      Updating the graph...
    {:else if live.status === "failed"}
      <button type="button" onclick={() => (live.status = "idle")}>Dismiss</button>
      <p>Update failed, showing the previous graph:</p>
      <pre>{live.message}</pre>
    {:else}
      {live.message}
    {/if}
  </div>
{/if}

<style>
  .notice {
    position: fixed;
    right: 1rem;
    bottom: 1rem;
    max-width: 28rem;
    padding: 0.5rem 0.75rem;
    border: 1px solid var(--border);
    border-radius: 0.375rem;
    background: var(--surface);
    color: var(--text);
  }
  .failed { border-color: var(--danger); max-height: 40vh; overflow: auto; }
  pre { margin: 0; white-space: pre-wrap; }
  p { margin: 0.25rem 0; }
</style>
