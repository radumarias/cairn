<script lang="ts">
  import type { CodeFile, Codebase } from "../../lib/atlas/codebase";
  import { explore } from "../../lib/atlas/explore.svelte";
  import { kindName, levelName, plural } from "../../lib/atlas/labels";
  import type { Shown } from "../../lib/atlas/links";
  import Cat from "../../lib/atlas/ui/Cat.svelte";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import Prose from "../../lib/atlas/ui/Prose.svelte";
  import { reachText } from "./atlas";
  import FileLinks from "./FileLinks.svelte";
  import InTrail from "./InTrail.svelte";
  import More from "./More.svelte";
  import Touch from "./Touch.svelte";

  interface Props {
    cb: Codebase;
    shown: Shown;
    f: CodeFile;
    /** The files a change to it would touch, when that is asked for. */
    touched: ReadonlyMap<number, number> | null;
    isHidden: boolean;
  }
  let { cb, shown, f, touched, isHidden }: Props = $props();

  const symbols = $derived(f.symbols.filter((s) => shown.symbol[s.i] || isHidden));
  const facts = $derived(
    [
      plural(f.lines, "line"),
      ...(f.level >= 0 ? [`${levelName(f.level).toLowerCase()} code`] : []),
      ...(f.changed === null ? [] : [f.changed === 0 ? "changed on the latest day" : `last changed ${plural(f.changed, "day")} before the latest commit`]),
    ].join(", "),
  );
</script>

<p class="meta"><Cat category={f.category} /><button type="button" class="link" onclick={() => explore.layer(f.layer)}>{cb.layers[f.layer]!.title}</button></p>
<h1 class="mono">{f.name}</h1>
<p class="path2">{f.path}</p>
{#if isHidden}<p class="warn">The filter hides this file. <button type="button" class="link" onclick={() => (explore.hidden = {})}>Show everything</button></p>{/if}
{#if f.summary}<p><Prose text={f.summary} /></p>{/if}
<p class="small">{facts}{f.inGraph ? "" : ". Not in the graph, so it has no links"}.</p>
<div class="acts">
  <button type="button" class="btn" onclick={() => (explore.code = { file: f.path, span: null })}><Icon n="code" />Open the code</button>
  <button
    type="button"
    class="ghost"
    onclick={() => {
      explore.openPath(f.i);
      explore.ends(f.i, null);
    }}><Icon n="route" /><span>Path from here</span></button
  >
  {#if f.inGraph}<Touch />{/if}
</div>
{#if touched}<p class="warn">{reachText(touched)}</p>{/if}
<InTrail {cb} file={f.i} />
{#if f.inGraph}
  <FileLinks {cb} links={shown.used[f.i]!} title="Used by" none="No link from another file" mark="used" />
  <FileLinks {cb} links={shown.uses[f.i]!} title="Uses" none="No link to another file" mark="uses" />
{/if}
{#if symbols.length}
  <section>
    <h2>{plural(symbols.length, "symbol")} inside</h2>
    <More list={symbols} first={12} class="symlist">
      {#snippet row(s)}
        <li><button type="button" onclick={() => explore.symbol(cb, s)}><code>{s.full}</code><span>{kindName(s.kind)}</span></button></li>
      {/snippet}
    </More>
  </section>
{/if}
