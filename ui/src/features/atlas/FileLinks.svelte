<script lang="ts">
  import { lineOf, type Codebase } from "../../lib/atlas/codebase";
  import { explore } from "../../lib/atlas/explore.svelte";
  import { plural } from "../../lib/atlas/labels";
  import type { Use } from "../../lib/atlas/links";
  import FileName from "../../lib/atlas/ui/FileName.svelte";
  import { usesText } from "./atlas";
  import More from "./More.svelte";

  /** The files on the other end of a file's links, with what kind they are of. */
  interface Props {
    cb: Codebase;
    links: ReadonlyMap<number, Use>;
    title: string;
    none: string;
    /** The mark, as the map colours these links. */
    mark: "uses" | "used";
  }
  let { cb, links, title, none, mark }: Props = $props();
  const list = $derived([...links].sort((a, b) => b[1].n - a[1].n));
</script>

<section class="links">
  <h2><i class="k {mark}"></i>{list.length ? `${title} ${plural(list.length, "file")}` : none}</h2>
  {#if list.length}
    <More {list} first={6}>
      {#snippet row([i, use])}
        {@const f = cb.files[i]!}
        <li>
          <button type="button" onclick={() => explore.file(f)}><FileName {f} /></button>
          <button type="button" class="link at" title="Show the line" onclick={() => (explore.code = lineOf(cb, cb.fileOf(use.first.from), use.first.line))}>{usesText(use.relations)}</button>
        </li>
      {/snippet}
    </More>
  {/if}
</section>
