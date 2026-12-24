<script lang="ts">
  import { sheetHref, stopHref } from "../../lib/atlas/address";
  import type { Chapter } from "../../lib/atlas/codebase";
  import { plural } from "../../lib/atlas/labels";
  import { progress } from "../../lib/atlas/progress.svelte";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import Prose from "../../lib/atlas/ui/Prose.svelte";
  import Stones from "../../lib/atlas/ui/Stones.svelte";
  import { minutesOf, stateOf } from "./trail";

  interface Props {
    chapter: Chapter;
    /** Its number, from 1. */
    n: number;
    open: boolean;
    onopen: () => void;
    route: readonly string[] | null;
  }
  let { chapter, n, open, onopen, route }: Props = $props();
  const state = $derived(stateOf(chapter, progress.read));
</script>

<article class="chapter" class:open>
  <button type="button" class="chead" aria-expanded={open} onclick={onopen}
    ><Stones done={state.done} total={state.total} s={40} /><span class="ct"><strong>{n}. {chapter.title}</strong><span><Prose text={chapter.goal} /></span></span><span class="cm"
      >{state.done ? `${state.done} of ${state.total}` : `${plural(state.total, "stop")}, ${minutesOf(chapter.stops)} min`}</span
    ><Icon n="down" /></button
  >
  {#if open}
    <ol class="stops">
      {#each chapter.stops as s, i (s.id)}
        <li>
          <a href={stopHref(s.id)} class:done={progress.read.has(s.id)} class:skip={route && !route.includes(s.id)}
            ><i>{#if progress.read.has(s.id)}<Icon n="check" s={13} />{:else}{i + 1}{/if}</i><span><Prose text={s.title} /></span>{#if progress.again(s.id)}<em>see again</em>{/if}</a
          >
        </li>
      {/each}
    </ol>
    <p class="onepage"><a class="link" href={sheetHref(chapter.id)}><Icon n="sheet" s={15} />This chapter on one page</a></p>
  {/if}
</article>
