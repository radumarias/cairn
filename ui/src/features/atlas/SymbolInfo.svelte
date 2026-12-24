<script lang="ts">
  import { placeOf, type Codebase, type CodeSymbol, type Link } from "../../lib/atlas/codebase";
  import { explore } from "../../lib/atlas/explore.svelte";
  import { kindName, levelName } from "../../lib/atlas/labels";
  import type { Shown } from "../../lib/atlas/links";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import Line from "../../lib/atlas/ui/Line.svelte";
  import Prose from "../../lib/atlas/ui/Prose.svelte";
  import { reachText } from "./atlas";
  import InTrail from "./InTrail.svelte";
  import SymbolLinks from "./SymbolLinks.svelte";
  import Touch from "./Touch.svelte";

  interface Props {
    cb: Codebase;
    shown: Shown;
    s: CodeSymbol;
    /** The files a change to it would touch, when that is asked for. */
    touched: ReadonlyMap<number, number> | null;
  }
  let { cb, shown, s, touched }: Props = $props();

  const file = $derived(cb.files[s.file]!);
  const counts = (e: Link) => shown.relation[e.relation]! && shown.sure[e.sure]!;
</script>

<p class="meta"><span>{kindName(s.kind)}</span><button type="button" class="link" onclick={() => explore.file(file)}>{file.short}</button></p>
<h1 class="mono">{s.full}</h1>
{#if s.signature}<pre class="sig"><Line text={s.signature} path={file.path} /></pre>{/if}
{#if s.summary}<p><Prose text={s.summary} /></p>{:else}<p class="small">No doc comment.</p>{/if}
<p class="small">Lines {s.start} to {s.end}{s.level >= 0 ? `, ${levelName(s.level).toLowerCase()}` : ""}.</p>
<div class="acts">
  <button type="button" class="btn" onclick={() => (explore.code = placeOf(cb, s))}><Icon n="code" />Open the code</button>
  <Touch />
</div>
{#if touched}<p class="warn">{reachText(touched)}</p>{/if}
<SymbolLinks {cb} links={cb.into[s.i]!.filter(counts)} end="from" title="Used by" none="Nothing uses it" mark="used" />
<SymbolLinks {cb} links={cb.from[s.i]!.filter(counts)} end="to" title="Uses" none="It uses nothing here" mark="uses" />
<InTrail {cb} file={s.file} />
