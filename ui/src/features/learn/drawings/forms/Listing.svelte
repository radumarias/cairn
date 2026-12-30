<script lang="ts">
  import type { Anchor, Codebase } from "../../../../lib/atlas/codebase";
  import { plural } from "../../../../lib/atlas/labels";
  import { paintLine, type PaintedLine } from "../../../../lib/atlas/paint";
  import { linesOf } from "../../../../lib/atlas/texts";
  import Ln from "./Ln.svelte";

  /** The function as text, with its line numbers. */
  interface Props {
    cb: Codebase;
    of: Anchor;
    /** The lines that stand out. */
    lit?: readonly number[];
    /** A line that was edited. */
    edit?: { line: number; text: string } | null;
    small?: boolean;
    online: (line: number) => void;
  }
  let { cb, of, lit = [], edit = null, small = false, online }: Props = $props();

  const first = $derived(of.span?.start ?? 1);
  const count = $derived((of.span?.end ?? first) - first + 1);
  let lines = $state.raw<readonly PaintedLine[]>([]);
  $effect(() => {
    const file = cb.file(of.file);
    let current = true;
    lines = [];
    // The numbers stand there from the start; without the text the drawing still works.
    if (file) linesOf(cb, file).then((l) => current && (lines = l), () => {});
    return () => (current = false);
  });
  /** Keeps the height of a line without text. */
  const EMPTY = " ";
  const text = (n: number): PaintedLine => (edit?.line === n ? paintLine(edit.text, of.file) : (lines[n - 1] ?? []));
</script>

<div class="txt" class:small role="group" aria-label="The {plural(count, 'line')}">
  {#each { length: count }, i (i)}
    {@const n = first + i}
    <div class="tl" class:lit={lit.includes(n)} class:new={edit?.line === n}>
      <button type="button" onclick={() => online(n)} aria-label="Line {n} in the file"><Ln {n} /></button><code>{#each text(n) as [cls, t], k (k)}{#if cls}<span class={cls}>{t}</span>{:else}{t}{/if}{:else}{EMPTY}{/each}</code>
    </div>
  {/each}
</div>
