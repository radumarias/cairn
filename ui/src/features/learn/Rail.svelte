<script lang="ts">
  import { endHref, homeHref, sheetHref, stopHref } from "../../lib/atlas/address";
  import type { Chapter } from "../../lib/atlas/codebase";
  import { bringIntoView } from "../../lib/atlas/diagrams/scroll";
  import { progress } from "../../lib/atlas/progress.svelte";
  import { session } from "../../lib/atlas/session.svelte";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import Prose from "../../lib/atlas/ui/Prose.svelte";
  import Stones from "../../lib/atlas/ui/Stones.svelte";
  import { entryOf, stateOf } from "./trail";

  /** The chapters at the side, with the stops of the one that is open. */
  let { chapters, chapter, stop }: { chapters: readonly Chapter[]; chapter: Chapter; stop: string } = $props();
  const close = () => (session.rail = false);

  let el = $state<HTMLElement>();
  // Of many chapters, the one that is open can be far down.
  $effect(() => {
    void chapter;
    const on = el?.querySelector<HTMLElement>(".rc.on > a");
    if (el && on) bringIntoView(el, on.offsetTop, on.offsetTop + on.offsetHeight);
  });
</script>

<nav class="rail" aria-label="Chapters" bind:this={el}>
  <a class="up" href={homeHref} onclick={close}><Icon n="left" s={14} />All chapters</a>
  {#each chapters as c (c.id)}
    {@const on = c === chapter}
    {@const s = stateOf(c, progress.read)}
    <div class="rc" class:on>
      <a href={stopHref(entryOf(c, progress.read).id)} aria-current={on ? "true" : undefined}><Stones done={s.done} total={s.total} s={26} /><span>{c.title}</span></a>
      {#if on}
        <ol>
          {#each c.stops as x, i (x.id)}
            <li>
              <a href={stopHref(x.id)} class:now={x.id === stop} class:done={progress.read.has(x.id)} class:again={progress.again(x.id)} aria-current={x.id === stop ? "step" : undefined} onclick={close}
                ><i>{i + 1}</i><span><Prose text={x.title} /></span></a
              >
            </li>
          {/each}
          <li><a class="end" href={sheetHref(c.id)} onclick={close}><i></i><span>On one page</span></a></li>
          <li><a class="end" href={endHref(c.id)} onclick={close}><i></i><span>What you can do now</span></a></li>
        </ol>
      {/if}
    </div>
  {/each}
</nav>
