<script lang="ts">
  import Seg from "../../../../lib/atlas/ui/Seg.svelte";
  import Head from "../Head.svelte";
  import { WHO, type FormProps } from "./forms";
  import Id from "./Id.svelte";
  import Legend from "./Legend.svelte";
  import Ln from "./Ln.svelte";

  /** The node in Cairn's memory, before and after Cairn has read the file. */
  let { f }: FormProps = $props();
  let late = $state(true);
  const own = $derived(f.node.fields.filter((x) => x.from !== "first").length);
  const more = $derived(f.node.callers - f.entry.callers);
</script>

<Head title="The node in Cairn's memory" text={late ? `${own} of ${f.node.fields.length} fields are Cairn's own work.` : "Before Cairn has read the file."}>
  <Seg small label="When" value={late ? "after" : "before"} options={[{ value: "before", title: "Before" }, { value: "after", title: "After" }]} onchange={(v) => (late = v === "after")} />
</Head>
<dl class="nrows">
  {#each f.node.fields as x, i (x.name)}
    {@const mine = x.from !== "first"}
    <div class="w-{WHO[x.from]}" class:none={!late && mine} class:fresh={late && mine} style:--d="{i * 40}ms">
      <dt>{x.name}</dt>
      {#key late}
        <dd>
          {#if !late && mine}{#if x.name === "span"}line <Ln n={f.of.span?.start ?? "?"} />{:else}{x.name === "kind" ? "unknown" : "None"}{/if}{:else if x.name === "id"}<Id t={String(x.value)} />{:else if x.name === "span"}lines <Ln n={String(x.value)} />{:else}{x.value}{/if}
        </dd>
      {/key}
    </div>
  {/each}
  <div class="w-c" class:none={!late} class:fresh={late}>
    <dt>callers</dt>
    <dd>{late ? `${f.node.callers}, of which ${more} worked out by Cairn` : f.entry.callers}</dd>
  </div>
</dl>
<Legend who={f.who} />
