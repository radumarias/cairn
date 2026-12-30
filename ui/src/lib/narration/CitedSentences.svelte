<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { get, type Schemas } from "../../api/client";
  import { CodeView } from "../code-view";
  import { PEEK_CONTEXT } from "./citations";

  let {
    paragraphs,
    oncite,
    onclose,
    label = (c) => `${c.file}:${c.line}`,
  }: {
    /** The text: one narration, or the paragraphs of a reply, where a sentence may cite nothing. One citation is open at a time. */
    paragraphs: (Schemas["Narration"] | Schemas["ReplyParagraph"])[];
    /**
     * Called when the reader opens a citation. Return true when the host shows
     * the cited code itself (its own code view), so no second peek opens here.
     * Such a host gives `onclose` too when a second click is to close the code;
     * without it every click shows the code again.
     */
    oncite?: (c: Schemas["Citation"]) => boolean | void;
    /** Called when the open citation is closed, so a host that showed its code can stop. */
    onclose?: () => void;
    /** How a citation reads. */
    label?: (c: Schemas["Citation"]) => string;
  } = $props();

  // A blank at the end of a line would be dropped.
  const SPACE = " ";

  let open = $state<Schemas["Citation"] | null>(null);
  let peek = $state<{ text: string; first: number } | { error: string } | null>(null);
  /** The host shows the open citation's code itself, so no peek opens here. */
  let hosted = $state(false);
  let seq = 0;

  function close() {
    seq++;
    if (hosted) onclose?.();
    open = null;
    peek = null;
    hosted = false;
  }

  // The host's mark goes with the sentences, as when they are written again.
  onDestroy(() => {
    if (hosted) onclose?.();
  });

  // A new text starts with no citation open.
  $effect(() => {
    void paragraphs;
    untrack(close);
  });

  async function show(c: Schemas["Citation"]) {
    if (open && open.file === c.file && open.line === c.line) {
      close();
      return;
    }
    // Another citation replaces the one the host showed.
    if (hosted) onclose?.();
    open = c;
    peek = null;
    const mine = ++seq;
    hosted = oncite?.(c) === true;
    if (hosted) {
      if (!onclose) open = null;
      return;
    }
    try {
      const start = Math.max(1, c.line - PEEK_CONTEXT);
      const s = await get("/api/source", { file: c.file, start, end: c.line + PEEK_CONTEXT });
      if (mine === seq) peek = { text: s.text, first: s.span.start };
    } catch (e) {
      if (mine === seq) peek = { error: e instanceof Error ? e.message : "could not load the code" };
    }
  }
</script>

<!-- Every second piece lies between backticks: a name from the code. It is printed as text, never as HTML. -->
{#snippet words(text: string)}{#each text.split(/`([^`]+)`/) as piece, i (i)}{#if i % 2}<code>{piece}</code>{:else}{piece}{/if}{/each}{/snippet}

{#each paragraphs as p, k (k)}<p class="sentences">
  {#each p.sentences as s, i (i)}
    <span class="sentence">{@render words(s.text)}
      {#each s.citations as c, j (j)}
        <button
          type="button"
          class="cite"
          class:active={open?.file === c.file && open?.line === c.line}
          aria-expanded={open?.file === c.file && open?.line === c.line}
          title="Open {c.file} at line {c.line}"
          onclick={() => show(c)}>{label(c)}</button>
      {/each}
    </span>{SPACE}
  {/each}
</p>{/each}
{#if open && !hosted}
  <div class="peek" role="region" aria-label="Code at {open.file}:{open.line}">
    <p class="where"><code>{open.file}</code>, line {open.line}</p>
    {#if peek === null}
      <p class="muted" role="status">Loading the code...</p>
    {:else if "error" in peek}
      <p class="error" role="alert">Could not load the code: {peek.error}</p>
    {:else}
      <CodeView text={peek.text} file={open.file} firstLine={peek.first} highlight={{ start: open.line, end: open.line }} />
    {/if}
  </div>
{/if}

<style>
  .sentences { margin: 0 0 var(--space-2, 8px); line-height: 1.5; }
  .cite {
    font: inherit; font-size: 0.8em; font-family: var(--mono, monospace);
    padding: 0 0.35em; margin-left: 0.15em; cursor: pointer;
    color: var(--accent, inherit); background: transparent;
    border: 1px solid var(--border, currentColor); border-radius: 4px;
  }
  .cite.active { background: var(--surface-2, transparent); }
  .peek { margin: var(--space-2, 8px) 0; }
  .where { margin: 0 0 4px; font-size: 0.85em; }
  .muted { color: var(--muted, inherit); }
  .error { color: var(--danger, inherit); }
</style>
