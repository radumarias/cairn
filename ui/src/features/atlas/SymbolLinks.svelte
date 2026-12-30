<script lang="ts">
  import { lineOf, type Codebase, type Link } from "../../lib/atlas/codebase";
  import { explore } from "../../lib/atlas/explore.svelte";
  import { relationVerb, sureText } from "../../lib/atlas/labels";
  import FileName from "../../lib/atlas/ui/FileName.svelte";
  import More from "./More.svelte";

  /**
   * What is on the other end of a symbol's links, one row for each, with the
   * line: the symbols, and the files as a whole that no symbol stands for. An
   * import, or code outside every function, is a link of its file.
   */
  interface Props {
    cb: Codebase;
    links: readonly Link[];
    end: "from" | "to";
    title: string;
    none: string;
    mark: "uses" | "used";
  }
  let { cb, links, end, title, none, mark }: Props = $props();
  const list = $derived.by(() => {
    const by = new Map(links.map((e) => [e[end], e]));
    const told = new Set([...by.keys()].filter((i) => i >= 0).map((i) => cb.fileOf(i)));
    const rows = [...by.values()];
    return [...rows.filter((e) => e[end] >= 0), ...rows.filter((e) => e[end] < 0 && !told.has(cb.fileOf(e[end])))];
  });
</script>

<section class="links">
  <h2><i class="k {mark}"></i>{list.length ? `${title} ${list.length.toLocaleString("en")}` : none}</h2>
  {#if list.length}
    <More {list} first={6}>
      {#snippet row(e)}
        {@const s = cb.symbols[e[end]]}
        {@const whole = cb.files[cb.fileOf(e[end])]!}
        {@const file = cb.fileOf(e.from)}
        {@const sure = sureText(e.sure, e.score)}
        <li>
          {#if s}<button type="button" onclick={() => explore.symbol(cb, s)}><span class="fname">{s.full}</span></button>
          {:else}<button type="button" onclick={() => explore.file(whole)}><FileName f={whole} /></button>{/if}
          <button type="button" class="link at" title="Show the line" onclick={() => (explore.code = lineOf(cb, file, e.line))}
            >{relationVerb(cb.relations[e.relation]!)}, {cb.files[file]!.name}{e.line ? `:${e.line}` : ""}{sure ? `, ${sure}` : ""}</button
          >
        </li>
      {/snippet}
    </More>
  {/if}
</section>
