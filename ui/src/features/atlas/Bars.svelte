<script lang="ts">
  import type { CodeFile } from "../../lib/atlas/codebase";
  import { explore } from "../../lib/atlas/explore.svelte";
  import Dot from "../../lib/atlas/ui/Dot.svelte";
  import FileName from "../../lib/atlas/ui/FileName.svelte";

  /** Files with a bar each. */
  let { list }: { list: { file: CodeFile; n: number; text: string }[] } = $props();
  const most = $derived(Math.max(1, ...list.map((x) => x.n)));
</script>

<ul class="bars">
  {#each list as { file, n, text } (file.i)}
    <li>
      <button type="button" onclick={() => explore.file(file)}
        ><span class="bn"><Dot category={file.category} /><FileName f={file} /></span><span class="bv">{text}</span><i style:width="{Math.max(2, (n / most) * 100)}%"></i></button
      >
    </li>
  {/each}
</ul>
