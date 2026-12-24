<script lang="ts">
  import { lineOf, type Codebase, type Link } from "../../lib/atlas/codebase";
  import { explore } from "../../lib/atlas/explore.svelte";
  import { relationVerb, sureText } from "../../lib/atlas/labels";
  import More from "./More.svelte";

  /** The symbols on the other end of a symbol's links, one row for each, with the line. */
  interface Props {
    cb: Codebase;
    links: readonly Link[];
    end: "from" | "to";
    title: string;
    none: string;
    mark: "uses" | "used";
  }
  let { cb, links, end, title, none, mark }: Props = $props();
  const list = $derived([...new Map(links.filter((e) => e[end] >= 0).map((e) => [e[end], e])).values()]);
</script>

<section class="links">
  <h2><i class="k {mark}"></i>{list.length ? `${title} ${list.length.toLocaleString("en")}` : none}</h2>
  {#if list.length}
    <More {list} first={6}>
      {#snippet row(e)}
        {@const s = cb.symbols[e[end]]!}
        {@const file = cb.fileOf(e.from)}
        {@const sure = sureText(e.sure, e.score)}
        <li>
          <button type="button" onclick={() => explore.symbol(cb, s)}><span class="fname">{s.full}</span></button>
          <button type="button" class="link at" title="Show the line" onclick={() => (explore.code = lineOf(cb, file, e.line))}
            >{relationVerb(cb.relations[e.relation]!)}, {cb.files[file]!.name}{e.line ? `:${e.line}` : ""}{sure ? `, ${sure}` : ""}</button
          >
        </li>
      {/snippet}
    </More>
  {/if}
</section>
