<script lang="ts">
  import type { Codebase, CodeFile, CodeSymbol } from "../codebase";
  import { lineOf, placeOf, type Place } from "../codebase";
  import { kindName, plural, relationVerb } from "../labels";
  import FileName from "../ui/FileName.svelte";
  import Prose from "../ui/Prose.svelte";
  import { besides, type Beside } from "./near";

  /** What a file holds in its own right: no parts of a type, no tests. */
  const TOLD = ["variant", "test", "unknown", "impl"];

  /** The surroundings of one symbol or file: who uses it, what it holds, what it uses. */
  interface Props {
    cb: Codebase;
    file: CodeFile;
    symbol?: CodeSymbol;
    onshow: (place: Place) => void;
  }
  let { cb, file, symbol, onshow }: Props = $props();

  let h = $state(0);
  const into = $derived(symbol ? cb.into[symbol.i]! : cb.links.filter((e) => cb.fileOf(e.to) === file.i));
  const out = $derived(symbol ? cb.from[symbol.i]! : cb.links.filter((e) => cb.fileOf(e.from) === file.i));
  const users = $derived(besides(cb, into, "from", file.i));
  const uses = $derived(besides(cb, out, "to", file.i));
  const inside = $derived(symbol ? file.symbols.filter((q) => q.owner === symbol.name && q.i !== symbol.i) : file.symbols.filter((q) => !TOLD.includes(q.kind) && !q.owner));
  /** As many as there is room for. */
  const files = $derived(Math.max(3, Math.min(9, Math.floor((h - 90) / 58))));
  const symbols = $derived(Math.max(4, Math.min(14, Math.floor((h - 210) / 30))));

  const said = (v: Beside) =>
    [...v.relations]
      .sort((a, b) => b[1] - a[1])
      .slice(0, 2)
      .map(([r, n]) => `${relationVerb(r)}${n > 1 ? ` ×${n}` : ""}`)
      .join(", ");
  const summary = $derived(symbol ? symbol.summary : file.summary);
</script>

{#snippet side(list: Beside[], cls: "in" | "out", title: string, none: string)}
  <div class="side {cls}">
    <h4>{list.length ? `${title} ${plural(list.length, "file")}` : none}</h4>
    {#each list.slice(0, files) as v (v.file.i)}
      <button type="button" onclick={() => onshow(lineOf(cb, v.file.i, cls === "in" ? v.first.line : 0))}><strong><FileName f={v.file} /></strong><span>{said(v)}</span></button>
    {/each}
    {#if list.length > files}<p class="more">and {list.length - files} more</p>{/if}
  </div>
{/snippet}

<div class="dia near" bind:clientHeight={h}>
  {@render side(users, "in", "Used by", "No other file uses it")}
  <div class="core">
    <p class="kind">{symbol ? kindName(symbol.kind) : "file"} in <FileName f={file} /></p>
    <h3 class="mono">{symbol ? symbol.full : file.name}</h3>
    {#if summary}<p class="doc"><Prose text={summary} /></p>{/if}
    {#if inside.length}
      <ul>
        {#each inside.slice(0, symbols) as q (q.i)}
          <li><button type="button" onclick={() => onshow(placeOf(cb, q))}><code>{q.name}</code><span>{kindName(q.kind)}</span></button></li>
        {/each}
      </ul>
      {#if inside.length > symbols}<p class="more">and {inside.length - symbols} more inside</p>{/if}
    {/if}
  </div>
  {@render side(uses, "out", "Uses", "It uses no other file")}
</div>
