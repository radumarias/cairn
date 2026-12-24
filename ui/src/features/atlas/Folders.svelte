<script lang="ts">
  import { explore } from "../../lib/atlas/explore.svelte";
  import Dot from "../../lib/atlas/ui/Dot.svelte";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import type { Folder } from "./atlas";
  import Self from "./Folders.svelte";

  /** What is in a folder. `isOpen` says which of the folders in it are open. */
  let { folder, isOpen, ontoggle }: { folder: Folder; isOpen: (path: string) => boolean; ontoggle: (path: string) => void } = $props();
  const selected = $derived(explore.selected?.type === "file" ? explore.selected.i : null);
</script>

<ul>
  {#each folder.folders as d (d.path)}
    {@const on = isOpen(d.path)}
    <li>
      <button type="button" class="folder" aria-expanded={on} onclick={() => ontoggle(d.path)}><Icon n={on ? "down" : "right"} s={13} /><span>{d.name}</span><b>{d.n.toLocaleString("en")}</b></button>
      {#if on}<Self folder={d} {isOpen} {ontoggle} />{/if}
    </li>
  {/each}
  {#each folder.files as f (f.i)}
    <li>
      <button type="button" class="leaf" class:on={selected === f.i} aria-current={selected === f.i ? "true" : undefined} onclick={() => explore.file(f)}><Dot category={f.category} /><span>{f.name}</span></button>
    </li>
  {/each}
</ul>
