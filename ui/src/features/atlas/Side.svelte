<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { Codebase } from "../../lib/atlas/codebase";
  import { explore, type Tab } from "../../lib/atlas/explore.svelte";
  import type { Between, Chain, Hop } from "../../lib/atlas/links";
  import type { Scene } from "../../lib/atlas/scene";
  import About from "./About.svelte";
  import FileInfo from "./FileInfo.svelte";
  import LayerInfo from "./LayerInfo.svelte";
  import PairInfo from "./PairInfo.svelte";
  import PathPanel from "./PathPanel.svelte";
  import SymbolInfo from "./SymbolInfo.svelte";
  import Tree from "./Tree.svelte";

  /** Beside the map: what is selected, all files, or the way between two of them. */
  interface Props {
    cb: Codebase;
    scene: Scene;
    /** The filter hides the file that is selected. */
    isHidden: boolean;
    chain: Chain | null;
    steps: Hop[] | null;
    step: number | null;
    two: [Between, Between] | null;
    onstep: (k: number) => void;
  }
  let { cb, scene, isHidden, chain, steps, step, two, onstep }: Props = $props();

  const shown = $derived(scene.shown);
  const selected = $derived(explore.selected);
  const TABS: { id: Tab; title: string }[] = [
    { id: "info", title: "Info" },
    { id: "files", title: "Files" },
    { id: "path", title: "Path" },
  ];
  function open(tab: Tab) {
    if (tab === "path") {
      const file = selected?.type === "symbol" ? cb.symbols[selected.i]!.file : selected?.type === "file" ? selected.i : null;
      explore.openPath(file);
      return;
    }
    // The code of a step goes with the way it is a step of.
    if (explore.path) explore.closePath();
    explore.tab = tab;
  }

  let body = $state<HTMLElement>();
  // Something else is read from its start. A row that was pressed is gone with what
  // it stood in, and the keyboard goes on from here, not from the top of the page.
  $effect.pre(() => {
    void [explore.tab, selected, explore.pair];
    const inside = untrack(() => body?.contains(document.activeElement));
    void tick().then(() => {
      body?.scrollTo?.(0, 0);
      if (inside && document.activeElement === document.body) body?.focus({ preventScroll: true });
    });
  });
</script>

<aside class="side">
  <div class="tabs" role="tablist">
    {#each TABS as t (t.id)}
      <button type="button" role="tab" id="atlas-tab-{t.id}" aria-controls="atlas-panel" aria-selected={explore.tab === t.id} onclick={() => open(t.id)}>{t.title}</button>
    {/each}
  </div>
  <div class="sbody" id="atlas-panel" role="tabpanel" tabindex="-1" aria-labelledby="atlas-tab-{explore.tab}" bind:this={body}>
    {#if explore.path}
      <PathPanel {cb} {shown} ahead={scene.ahead ?? null} {chain} {steps} {step} {onstep} />
    {:else if explore.tab === "files"}
      <Tree {cb} {shown} />
    {:else if selected?.type === "file"}
      {#key selected.i}<FileInfo {cb} {shown} f={cb.files[selected.i]!} touched={scene.distance ?? null} {isHidden} />{/key}
    {:else if selected?.type === "symbol"}
      {#key selected.i}<SymbolInfo {cb} {shown} s={cb.symbols[selected.i]!} touched={scene.distance ?? null} />{/key}
    {:else if two && selected && explore.pair !== null}
      {#key `${selected.i} ${explore.pair}`}<PairInfo {cb} a={selected.i} b={explore.pair} {two} />{/key}
    {:else if selected}
      <LayerInfo {cb} {shown} layer={cb.layers[selected.i]!} />
    {:else}
      <About {cb} {shown} />
    {/if}
  </div>
</aside>
