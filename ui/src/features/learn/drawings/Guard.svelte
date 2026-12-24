<script lang="ts">
  import Icon from "../../../lib/atlas/ui/Icon.svelte";
  import Seg from "../../../lib/atlas/ui/Seg.svelte";
  import type { GuardData } from "./data";
  import Head from "./Head.svelte";
  import type { DrawingProps } from ".";

  /** A function that names every field of a type, and what the compiler says when there is a new one. */
  let { cb, drawing, onshow }: DrawingProps = $props();
  const d = $derived(drawing.data as GuardData);
  const type = $derived(cb.symbol(d.of.node));

  /** `whole`: the type is taken apart with every field named. `each`: field by field. */
  let form = $state<"whole" | "each">("whole");
  /** What becomes of the field that was added. */
  let added = $state<"no" | "undecided" | "counts" | "ignored">("no");
  const fields = $derived([...d.fields, ...(added === "no" ? [] : [{ name: d.added, skip: added === "ignored" }])]);
  const broken = $derived(form === "whole" && added === "undecided");
  const quiet = $derived(form === "each" && added !== "no");
  const says = $derived(added === "no" ? d.says.whole : broken ? d.says.broken : quiet ? d.says.quiet : added === "counts" ? d.says.counts : d.says.ignored);
  const by = $derived(d.by);

  function choose(v: "whole" | "each") {
    form = v;
    if (added !== "no") added = "undecided";
  }
</script>

<Head title={d.title} text={says}>
  <Seg small label="How it is written" value={form} options={[{ value: "whole", title: "As it is" }, { value: "each", title: "Field by field" }]} onchange={choose} />
</Head>
<div class="guard">
  <section>
    <h4>{type?.kind ?? "struct"} {type?.name ?? cb.label(d.of)}</h4>
    <div class="toks">{#each fields as f (f.name)}<span class="tok on" class:new={f.name === d.added}>{f.name}</span>{/each}</div>
    {#if added === "no"}
      <button type="button" class="btn" onclick={() => (added = "undecided")}><Icon n="plus" s={14} />Add a field, {d.added}</button>
    {:else}
      <button type="button" class="ghost" onclick={() => (added = "no")}>Take it out again</button>
    {/if}
  </section>
  <section>
    <h4>{d.forms[form]}</h4>
    <div class="toks">
      {#each fields as f (f.name)}
        {@const missed = f.name === d.added && (broken || quiet)}
        <span class="tok {missed ? 'miss' : f.skip ? 'skip' : 'on'}">{missed ? `${f.name}?` : f.skip && form === "whole" ? `${f.name}: _` : f.name}</span>
      {/each}
    </div>
    {#if quiet}
      <p class="hush"><Icon n="warn" />{d.hush}</p>
    {:else if !broken && by}
      <button type="button" class="link" onclick={() => onshow(by)}><Icon n="code" s={14} />See the function</button>
    {/if}
  </section>
</div>
{#if broken}
  <div class="build">
    <pre class="err">{d.error.join("\n")}</pre>
    <p>{d.ask}</p>
    <div class="ctl"><button type="button" class="btn" onclick={() => (added = "counts")}>{d.yes}</button><button type="button" class="ghost" onclick={() => (added = "ignored")}>{d.no}</button></div>
  </div>
{/if}
