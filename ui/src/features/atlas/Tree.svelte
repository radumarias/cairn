<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import type { Codebase } from "../../lib/atlas/codebase";
  import { plural } from "../../lib/atlas/labels";
  import type { Shown } from "../../lib/atlas/links";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import { folderOf, matching } from "./atlas";
  import Folders from "./Folders.svelte";

  /** All files as text: what the map shows, for the keyboard and for screen readers. */
  let { cb, shown }: { cb: Codebase; shown: Shown } = $props();

  /** More than this would be no answer to a search, and slow to draw. */
  const MOST = 300;
  let text = $state("");
  const opened = new SvelteSet<string>();

  const visible = $derived(cb.files.filter((f) => shown.file[f.i]));
  const hits = $derived(text.trim() ? matching(visible, text, visible.length) : null);
  const root = $derived(folderOf(hits ? hits.slice(0, MOST).sort((a, b) => a.i - b.i) : visible));
  const hidden = $derived(cb.files.length - shown.files);
</script>

<label class="find"><Icon n="search" /><input type="search" bind:value={text} placeholder="Find a file" aria-label="Find a file" /></label>
<div class="tree">
  <Folders folder={root} isOpen={(p) => hits !== null || opened.has(p)} ontoggle={(p) => !hits && (opened.delete(p) || opened.add(p))} />
</div>
{#if !root.n}<p class="small">No file matches.</p>{/if}
{#if hits && hits.length > MOST}<p class="small">These are {MOST} of {hits.length.toLocaleString("en")} files. Type more of the name.</p>{/if}
{#if hidden}<p class="small">{plural(hidden, "file")} hidden by the filter.</p>{/if}
