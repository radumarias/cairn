<script lang="ts">
  import { tick } from "svelte";
  import { atlasHref, go, stopHref } from "../../../lib/atlas/address";
  import type { CodeFile, CodeSymbol, StopAt } from "../../../lib/atlas/codebase";
  import { explore } from "../../../lib/atlas/explore.svelte";
  import { kindName } from "../../../lib/atlas/labels";
  import { loader } from "../../../lib/atlas/load.svelte";
  import Dialog from "../../../lib/atlas/ui/Dialog.svelte";
  import Dot from "../../../lib/atlas/ui/Dot.svelte";
  import FileName from "../../../lib/atlas/ui/FileName.svelte";
  import Icon from "../../../lib/atlas/ui/Icon.svelte";
  import Prose from "../../../lib/atlas/ui/Prose.svelte";
  import { find } from "./find";

  /** The search of the Learn, Explore and Flows views: one field for lessons, files and symbols. */
  let isOpen = $state(false);
  let text = $state("");
  let at = $state(0);
  let input = $state<HTMLInputElement>();
  let list = $state<HTMLElement>();

  const cb = $derived(loader.codebase);
  type Row = { type: "lesson"; x: StopAt } | { type: "file"; x: CodeFile } | { type: "symbol"; x: CodeSymbol };
  const groups = $derived.by((): { title: string; first: number; rows: Row[] }[] => {
    if (!cb) return [];
    const f = find(cb, text);
    const all: { title: string; rows: Row[] }[] = [
      { title: "Lessons", rows: f.lessons.map((x) => ({ type: "lesson", x })) },
      { title: "Files", rows: f.files.map((x) => ({ type: "file", x })) },
      { title: "Symbols", rows: f.symbols.map((x) => ({ type: "symbol", x })) },
    ];
    let first = 0;
    return all.filter((g) => g.rows.length).map((g) => ({ ...g, first: (first += g.rows.length) - g.rows.length }));
  });
  const rows = $derived(groups.flatMap((g) => g.rows));

  export async function show(): Promise<void> {
    text = "";
    at = 0;
    isOpen = true;
    await tick();
    input?.focus();
  }

  function open(row: Row | undefined) {
    if (!row || !cb) return;
    isOpen = false;
    if (row.type === "lesson") return go(stopHref(row.x.stop.id));
    explore.code = null;
    if (row.type === "file") explore.file(row.x);
    else explore.symbol(cb, row.x, { open: true });
    go(atlasHref);
  }
  function choose(i: number) {
    at = Math.max(0, Math.min(rows.length - 1, i));
    void tick().then(() => list?.querySelector(".on")?.scrollIntoView?.({ block: "nearest" }));
  }
  function onkeydown(e: KeyboardEvent) {
    if (e.isComposing) return;
    if (e.key === "ArrowDown") choose(at + 1);
    else if (e.key === "ArrowUp") choose(at - 1);
    else if (e.key === "Enter") open(rows[at]);
    else return;
    e.preventDefault();
  }
  function onkey(e: KeyboardEvent) {
    if (!(e.ctrlKey || e.metaKey) || e.shiftKey || e.altKey || e.repeat || e.key.toLowerCase() !== "k") return;
    // Not over another dialog.
    if (!isOpen && document.querySelector("[aria-modal='true']")) return;
    e.preventDefault();
    if (isOpen) isOpen = false;
    else void show();
  }
</script>

<svelte:window onkeydown={onkey} />

{#if isOpen}
  <div class="lx">
    <Dialog class="search" label="Search" onclose={() => (isOpen = false)}>
      <label class="find big"
        ><Icon n="search" /><input
          bind:this={input}
          type="search"
          role="combobox"
          aria-label="Search"
          aria-expanded={rows.length > 0}
          aria-controls="search-results"
          aria-activedescendant={rows.length ? `search-row-${at}` : undefined}
          autocomplete="off"
          spellcheck="false"
          placeholder="Lessons, files and symbols"
          bind:value={text}
          oninput={() => (at = 0)}
          {onkeydown}
        /></label
      >
      <div class="results" bind:this={list}>
        <div id="search-results" role="listbox" aria-label="Results">
          {#each groups as g (g.title)}
            <section role="group" aria-label={g.title}>
              <h3>{g.title}</h3>
              {#each g.rows as row, k (k)}
                {@const i = g.first + k}
                <button type="button" role="option" id="search-row-{i}" tabindex="-1" aria-selected={i === at} class:on={i === at} onclick={() => open(row)} onpointermove={() => (at = i)}>
                  {#if row.type === "lesson"}<span><Prose text={row.x.stop.title} /></span><em>{row.x.chapter.title}</em>
                  {:else if row.type === "file"}<span><Dot category={row.x.category} /><FileName f={row.x} /></span><em>{cb?.layers[row.x.layer]?.title}</em>
                  {:else}<span><span class="fname">{row.x.full}</span></span><em>{kindName(row.x.kind)} in {cb?.files[row.x.file]?.short}</em>{/if}
                </button>
              {/each}
            </section>
          {/each}
        </div>
        {#if !cb}<p class="small" role="status">Reading the graph…</p>
        {:else if !text.trim()}<p class="small">Type part of a name. Arrow keys choose, Enter opens.</p>
        {:else if !rows.length}<p class="small" role="status">Nothing in {cb.name} is called that.</p>{/if}
      </div>
    </Dialog>
  </div>
{/if}
