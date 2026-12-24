<script lang="ts">
  import Icon from "../../../lib/atlas/ui/Icon.svelte";
  import type { IconName } from "../../../lib/atlas/ui/icons";
  import Prose from "../../../lib/atlas/ui/Prose.svelte";
  import type { DiskData } from "./data";
  import Head from "./Head.svelte";
  import type { DrawingProps } from ".";

  /** The files a program leaves behind. Delete one and see what is lost. */
  let { drawing, onshow }: DrawingProps = $props();
  const d = $derived(drawing.data as DiskData);

  let chosen = $state<string | null>(null);
  let gone = $state.raw<string[]>([]);
  const file = $derived(d.files.find((f) => f.id === chosen) ?? d.files[0]!);
  const off = $derived(gone.includes(file.id));
  const flip = () => (gone = off ? gone.filter((id) => id !== file.id) : [...gone, file.id]);

  const GIT: Record<"yes" | "no" | "maybe", [string, IconName]> = { yes: ["In git", "check"], no: ["Stays here", "close"], maybe: ["Your choice", "help"] };
</script>

<Head title={d.title} text={gone.length ? `${gone.length} of ${d.files.length} deleted. ${d.safe}` : "Click a line. Then delete it, here it is only a drawing."} />
<div class="disk">
  <div class="tree2" role="group" aria-label="Files that are written">
    <p class="root"><code>{d.root}</code></p>
    {#each d.files as f (f.id)}
      {@const [said, icon] = GIT[f.git]}
      <button type="button" class="fl" class:on={f === file} class:gone={gone.includes(f.id)} aria-pressed={f === file} onclick={() => (chosen = f.id)}
        ><code>{f.name}</code><span class="who"><Prose text={f.who} /></span><span class="git {f.git}"><Icon n={icon} s={13} />{said}</span></button
      >
    {/each}
  </div>
  <article class="fcard" class:gone={off}>
    <h4><code>{file.name}</code></h4>
    {#if off}
      <p class="lost"><strong>What you lose:</strong> <Prose text={file.lose} /></p>
    {:else}
      <p><Prose text={file.text} /></p>
      {#if file.optional}<p class="small">Only there if somebody uses it.</p>{/if}
      {#if file.holds}<dl>{#each file.holds as h (h.name)}<div><dt><code>{h.name}</code></dt><dd><Prose text={h.text} /></dd></div>{/each}</dl>{/if}
    {/if}
    <div class="ctl">
      <button type="button" class={off ? "btn" : "ghost"} onclick={flip}>{off ? "Put it back" : "Delete it"}</button>
      {#if file.at}{@const at = file.at}<button type="button" class="link" onclick={() => onshow(at)}><Icon n="code" s={14} />Where it is written</button>{/if}
    </div>
  </article>
</div>
