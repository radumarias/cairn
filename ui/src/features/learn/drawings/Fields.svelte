<script lang="ts">
  import { plural } from "../../../lib/atlas/labels";
  import { bare } from "../../../lib/atlas/text";
  import Seg from "../../../lib/atlas/ui/Seg.svelte";
  import type { By, FieldsData, Value } from "./data";
  import Head from "./Head.svelte";
  import type { DrawingProps } from ".";

  /** The fields of a type before and after Cairn has read the source. */
  let { cb, drawing, onshow }: DrawingProps = $props();
  const d = $derived(drawing.data as FieldsData);

  let picked = $state(0);
  let late = $state(true);
  const sample = $derived(d.samples[picked]!);
  const filled = $derived(sample.values.filter(([a, b]) => a === null && b !== null).length);
  const said = $derived(late ? d.second.says.replace("{n}", plural(filled, "empty field")) : d.first.says);

  const CLASS: Record<By, string> = { first: "graphify", second: "cairn", both: "both" };
  const show = (v: Value) => (v === null ? "None" : String(v));
</script>

<Head title={`\`${cb.label(d.of)}\` for ${sample.name}`} text={said}>
  <Seg small label="When" value={late ? "after" : "before"} options={[{ value: "before", title: d.first.when }, { value: "after", title: d.second.when }]} onchange={(v) => (late = v === "after")} />
</Head>
<div class="picks" role="group" aria-label="Example">
  {#each d.samples as s, i (i)}<button type="button" class="chip" class:sel={i === picked} aria-pressed={i === picked} onclick={() => (picked = i)}>{s.title}</button>{/each}
</div>
<div class="frows">
  {#each d.fields as f, i (f.name)}
    {@const [before, after] = sample.values[i] ?? [null, null]}
    {@const value = late ? after : before}
    <button
      type="button"
      class="fr {CLASS[f.from]}"
      class:none={value === null}
      class:fresh={late && before !== after}
      title={bare(f.text)}
      style:--d="{i * 45}ms"
      onclick={() => onshow(f.at ?? d.of)}><code>{f.name}</code>{#key `${late} ${picked}`}<span>{show(value)}</span>{/key}</button
    >
  {/each}
</div>
<p class="legend"><i class="k uses"></i>{d.first.from}<i class="k l3"></i>{d.second.from}<span class="small">Click a field to see it in the code.</span></p>
