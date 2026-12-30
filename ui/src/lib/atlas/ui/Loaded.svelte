<script lang="ts">
  import type { Snippet } from "svelte";
  import "../styles";
  import type { Codebase } from "../codebase";
  import { loader } from "../load.svelte";
  import { progress } from "../progress.svelte";

  /**
   * The frame of the Learn, Explore and Flows views: it fetches the codebase,
   * and says so when that, or keeping the reader's progress, fails.
   */
  interface Props {
    /** The view's name in the style sheet. */
    page: string;
    children: Snippet<[Codebase]>;
  }
  let { page, children }: Props = $props();
  void loader.open();
  const cb = $derived(loader.codebase);
</script>

<div class="lx">
  <div class="main {page}">
    {#if progress.error}
      <p class="unsaved" role="alert">{progress.error} <button type="button" class="link" onclick={() => progress.retry()}>Try again</button></p>
    {/if}
    {#if cb}
      {@render children(cb)}
    {:else if loader.error}
      <div class="page">
        <h1>Something is missing</h1>
        <p role="alert">{loader.error}</p>
        <button type="button" class="btn" onclick={() => loader.retry()}>Try again</button>
      </div>
    {:else}
      <p class="boot" role="status">Reading the graph…</p>
    {/if}
  </div>
</div>
