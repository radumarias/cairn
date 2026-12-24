<script lang="ts">
  import { untrack } from "svelte";
  import { ApiError } from "../../../api/client";
  import type { Codebase, Place } from "../codebase";
  import type { PaintedLine } from "../paint";
  import { ideasOf, linesOf, marksOf, type Idea } from "../texts";
  import FileName from "./FileName.svelte";
  import Icon from "./Icon.svelte";

  /**
   * A whole file, with only the visible lines in the page. The lines that are
   * meant stand out, and small marks in the margin explain ideas of the
   * language. With `pick`, one of the lines is the answer to a question.
   */
  interface Props {
    cb: Codebase;
    place: Place;
    pick?: boolean;
    onpick?: (line: number) => void;
    /** What the answer was. */
    result?: { right: readonly number[]; wrong: number | null } | null;
    onclose?: () => void;
    /** Called to show the file on the map. */
    onexplore?: (file: number) => void;
  }
  let { cb, place, pick = false, onpick, result = null, onclose, onexplore }: Props = $props();

  const LINE = 21;

  const file = $derived(cb.file(place.file));
  let lines = $state.raw<readonly PaintedLine[] | null>(null);
  let failed = $state<string | null>(null);
  let ideas = $state.raw<readonly Idea[]>([]);

  $effect(() => {
    const f = file;
    let current = true;
    lines = null;
    failed = null;
    ideas = [];
    note = null;
    if (!f) {
      failed = "This file is not in the graph.";
      return;
    }
    linesOf(cb, f).then(
      (l) => current && (lines = l),
      (e: unknown) => current && (failed = e instanceof ApiError ? e.message : "The text of this file could not be loaded. Try again in a moment."),
    );
    // The marks are an extra: without them the code still reads.
    ideasOf(cb, f).then(
      (l) => current && (ideas = l),
      () => {},
    );
    return () => (current = false);
  });

  const start = $derived(place.span?.start ?? 1);
  const end = $derived(place.span?.end ?? file?.lines ?? start);
  const whole = $derived(!place.span || (start === 1 && end >= (file?.lines ?? 1)));

  let box = $state<HTMLElement>();
  let h = $state(0);
  let top = $state(0);
  /** The line whose mark is open, and the line the keyboard is on. */
  let note = $state<number | null>(null);
  let cursor = $state<number | null>(null);

  // The lines that are meant come into view, with some air above them. Another
  // height, as when a banner grows, does not take the reader back there.
  const sized = $derived(h > 0);
  $effect(() => {
    void [lines, place, pick];
    if (!lines || !box || !sized) return;
    const need = (end - start + 1) * LINE;
    const room = untrack(() => box!.clientHeight);
    const y = whole ? 0 : need < room - 6 * LINE ? (start - 1) * LINE - Math.min((room - need) / 2, 8 * LINE) : (start - 3) * LINE;
    box.scrollTop = Math.max(0, y);
    box.scrollLeft = 0;
    top = box.scrollTop;
    cursor = pick ? start : null;
    note = null;
  });

  const marks = $derived(marksOf(pick ? [] : ideas, whole ? null : place.span));
  const open = $derived(note === null ? undefined : marks.get(note));

  const from = $derived(Math.max(0, Math.floor(top / LINE) - 12));
  const to = $derived(Math.min(lines?.length ?? 0, Math.ceil((top + (h || 600)) / LINE) + 12));
  const wide = $derived(String(lines?.length ?? 1).length);

  function onkeydown(e: KeyboardEvent) {
    if (!pick || cursor === null || !box) return;
    const d = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    if (d) {
      e.preventDefault();
      cursor = Math.min(end, Math.max(start, cursor + d));
      const y = (cursor - 1) * LINE;
      if (y < box.scrollTop + LINE) box.scrollTop = y - LINE;
      else if (y > box.scrollTop + box.clientHeight - 2 * LINE) box.scrollTop = y - box.clientHeight + 3 * LINE;
    } else if (e.key === "Enter") {
      e.preventDefault();
      e.stopPropagation();
      onpick?.(cursor);
    }
  }
  function choose(n: number) {
    cursor = n;
    onpick?.(n);
  }
</script>

{#snippet text(line: PaintedLine)}{#each line as [cls, t], i (i)}{#if cls}<span class={cls}>{t}</span>{:else}{t}{/if}{/each}{/snippet}

<section class="code" aria-label="Code of {place.file}">
  <header class="codehead">
    <span class="path">{#if file}<FileName f={file} />{:else}{place.file}{/if}</span>
    {#if !whole}<span class="lines">{start === end ? `line ${start}` : `lines ${start} to ${end}`}</span>{/if}
    <span class="grow"></span>
    {#if onexplore && file}<button type="button" class="ghost" onclick={() => onexplore(file.i)}><Icon n="map" /><span>Show in Explore</span></button>{/if}
    {#if onclose}<button type="button" class="ghost sq" onclick={onclose} aria-label="Close the code"><Icon n="close" /></button>{/if}
  </header>
  <!-- The box scrolls, so the keyboard must reach it. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div
    class="codebox"
    class:picking={pick}
    bind:this={box}
    bind:clientHeight={h}
    tabindex="0"
    role={pick ? "listbox" : "region"}
    aria-label={pick ? "Lines to choose from. Use the arrow keys and Enter." : `Text of ${place.file}`}
    aria-activedescendant={pick && cursor !== null ? `line-${cursor}` : undefined}
    onscroll={() => (top = box!.scrollTop)}
    {onkeydown}
  >
    {#if failed}
      <p class="wait" role="alert">{failed}</p>
    {:else if !lines}
      <p class="wait">Opening {file?.name ?? place.file}…</p>
    {:else}
      <div class="codein" style:height="{lines.length * LINE}px" role={pick ? "presentation" : undefined}>
        {#each lines.slice(from, to) as line, k (from + k)}
          {@const n = from + k + 1}
          {@const meant = n >= start && n <= end}
          {#if pick && meant}
            <!-- The list has the keyboard: arrow keys and Enter. -->
            <!-- svelte-ignore a11y_click_events_have_key_events -->
            <div
              class="ln can"
              class:cur={cursor === n}
              class:right={result?.right.includes(n)}
              class:wrong={result?.wrong === n && !result.right.includes(n)}
              style:top="{(n - 1) * LINE}px"
              id="line-{n}"
              role="option"
              tabindex="-1"
              aria-selected={cursor === n}
              onclick={() => choose(n)}
            >
              <span class="no" style:width="{wide + 3}ch">{n}</span><span class="nomark"></span><span class="tx">{@render text(line)}</span>
            </div>
          {:else}
            <div
              class="ln"
              class:out={!whole && !meant}
              class:hit={!whole && !pick && start === end && n === start}
              class:right={result?.right.includes(n)}
              class:wrong={result?.wrong === n && !result.right.includes(n)}
              style:top="{(n - 1) * LINE}px"
            >
              <span class="no" style:width="{wide + 3}ch">{n}</span>
              {#if marks.has(n)}
                <button type="button" class="mark" aria-label="Explained: {marks.get(n)!.title}" aria-expanded={note === n} onclick={() => (note = note === n ? null : n)}></button>
              {:else}<span class="nomark"></span>{/if}<span class="tx">{@render text(line)}</span>
            </div>
          {/if}
        {/each}
        {#if open && note !== null}
          <div class="rnote" style:top="{note * LINE + 4}px" role="note">
            <strong>{open.title}</strong>
            <p>{open.text.replace(/`/g, "")}</p>
            <button type="button" class="ghost sq" aria-label="Close the note" onclick={() => (note = null)}><Icon n="close" /></button>
          </div>
        {/if}
      </div>
    {/if}
  </div>
</section>
