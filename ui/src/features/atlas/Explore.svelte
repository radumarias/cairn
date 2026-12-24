<script lang="ts">
  import { stopHref } from "../../lib/atlas/address";
  import type { Aim, Hit } from "../../lib/atlas/camera";
  import type { Codebase } from "../../lib/atlas/codebase";
  import { explore } from "../../lib/atlas/explore.svelte";
  import { ahead, between, facetsOf, hops, reach, route, toggled } from "../../lib/atlas/links";
  import { progress } from "../../lib/atlas/progress.svelte";
  import type { Scene } from "../../lib/atlas/scene";
  import { session } from "../../lib/atlas/session.svelte";
  import CodeView from "../../lib/atlas/ui/CodeView.svelte";
  import Dot from "../../lib/atlas/ui/Dot.svelte";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import MapView from "../../lib/atlas/ui/MapView.svelte";
  import Popover from "../../lib/atlas/ui/Popover.svelte";
  import Seg from "../../lib/atlas/ui/Seg.svelte";
  import type { Category } from "../../lib/atlas/labels";
  import { viewKeyBlocked } from "../shortcuts/shortcuts";
  import { coloursOf, filtered, pairOf, stepPlace } from "./atlas";
  import Filters from "./Filters.svelte";
  import Layers from "./Layers.svelte";
  import Side from "./Side.svelte";

  /** The whole codebase as a map, with filters, and what is selected beside it. */
  let { cb }: { cb: Codebase } = $props();

  const facets = $derived(facetsOf(cb));
  const categories = $derived(facets.find((g) => g.id === "category")?.values ?? []);
  const shown = $derived(filtered(cb, explore.hidden));

  const selected = $derived(explore.selected);
  const file = $derived(selected?.type === "file" ? selected.i : selected?.type === "symbol" ? cb.symbols[selected.i]!.file : null);
  const isHidden = $derived(file !== null && !shown.file[file]);
  const touched = $derived(explore.reaching && file !== null ? reach(cb, shown, { file, symbol: selected?.type === "symbol" ? selected.i : undefined }) : null);

  // ---- the way between two files

  const chain = $derived(explore.path && explore.from !== null && explore.to !== null && explore.from !== explore.to ? route(shown, explore.from, explore.to) : null);
  const steps = $derived(chain && hops(cb, shown, chain));
  const step = $derived(steps && explore.step !== null ? Math.min(explore.step, steps.length) : null);
  /** Until there is a way: the files that can be reached, and in how many steps. */
  const open = $derived(explore.path && explore.from !== null && !chain && shown.file[explore.from] ? ahead(shown, explore.from) : null);

  function walkTo(k: number) {
    if (!steps) return;
    explore.step = k;
    explore.code = stepPlace(cb, steps, k);
  }

  // ---- the links between two layers

  const two = $derived(selected?.type === "layer" && explore.pair !== null ? between(cb, shown, selected.i, explore.pair) : null);
  const pair = $derived(two && pairOf(selected!.i, explore.pair!, two));

  // ---- the map

  const scene = $derived<Scene>({
    shown,
    symbols: explore.symbols,
    colour: explore.colour,
    distance: touched,
    chain: chain?.files,
    hop: step,
    ahead: open,
    pair,
    selected: isHidden || explore.path || pair ? null : selected,
    read: progress.read,
  });
  const pins = $derived(chain?.files.map((f, k) => ({ file: f, n: k + 1 })) ?? []);
  const aim = $derived.by((): Aim => {
    if (chain) return step === null ? { files: chain.files, close: 0.8 } : { files: chain.files.slice(Math.min(step, chain.files.length - 2)).slice(0, 2), close: 0.9 };
    if (pair?.on.size) return { files: [...pair.on], close: 0.7 };
    if (touched || file === null || isHidden) return {};
    if (selected?.type === "symbol" && explore.symbols) return { files: [file], symbols: [selected.i], close: 1.6 };
    return explore.close ? { files: [file], close: cb.files.length < 40 ? 1.2 : 0.85 } : {};
  });

  function onpick(hit: Hit | null, pin?: number) {
    if (explore.path) {
      // With the symbols shown, most of a file is its symbols.
      const at = hit?.type === "symbol" ? cb.symbols[hit.i]!.file : hit?.type === "file" ? hit.i : null;
      if (pin !== undefined) walkTo(pin - 1);
      // The first press is where the way starts, the next one where it ends, and then it starts anew.
      else if (at === null) explore.code = null;
      else if (explore.from === null || explore.to !== null) explore.ends(at, null);
      else explore.ends(explore.from, at);
    } else if (!hit) explore.clear();
    else if (hit.type === "layer") {
      if (selected?.type === "layer" && selected.i === hit.i) explore.clear();
      else explore.layer(hit.i);
    } else {
      const close = explore.close && file !== null;
      if (hit.type === "file") explore.file(cb.files[hit.i]!, close);
      else explore.symbol(cb, cb.symbols[hit.i]!, { close });
    }
  }

  /** The height of the map, whose lower part the code covers. */
  let h = $state(0);
  const drawer = $derived(explore.code ? Math.round(h * 0.54) : 0);

  function onkeydown(e: KeyboardEvent) {
    if (viewKeyBlocked(e)) return;
    const turn = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (turn) {
      const own = e.target instanceof Element && e.target.closest(".codebox, canvas");
      if (step === null || own) return;
      e.preventDefault();
      if (step + turn >= 0 && step + turn <= steps!.length) walkTo(step + turn);
    } else if (e.key === "f") {
      e.preventDefault();
      explore.panel = !explore.panel;
    } else if (e.key === "s") explore.symbols = !explore.symbols;
    else if (e.key === "Escape") back();
  }
  /** Takes back the last thing that was opened. */
  function back() {
    if (step !== null) {
      explore.step = null;
      explore.code = null;
    } else if (two) {
      explore.pair = null;
      explore.code = null;
    } else if (explore.code) explore.code = null;
    else if (explore.path) explore.closePath();
    else if (explore.reaching) explore.reaching = false;
    else explore.clear();
  }
</script>

<svelte:window {onkeydown} />

<div class="explore">
  <div class="tools">
    {#if session.back && cb.stops.has(session.back)}
      <a class="btn backto" href={stopHref(session.back)} onclick={() => (session.back = null)}><Icon n="left" />Back to stop {cb.stops.get(session.back)!.index + 1}</a>
    {/if}
    <div class="chips" role="group" aria-label="Types of file">
      {#each categories as c (c.value)}
        {@const off = explore.hidden.category?.has(c.value) ?? false}
        <button
          type="button"
          class="chip"
          class:off
          aria-pressed={!off}
          title="{off ? 'Show' : 'Hide'} {c.title.toLowerCase()} files"
          onclick={() => (explore.hidden = toggled(explore.hidden, "category", c.value))}><Dot category={c.value as Category} />{c.title}<b>{c.count.toLocaleString("en")}</b></button
        >
      {/each}
    </div>
    <span class="grow"></span>
    <Seg
      small
      label="What to show"
      value={explore.symbols ? "symbols" : "files"}
      options={[
        { value: "files", title: "Files" },
        { value: "symbols", title: "+ Symbols", tip: "Functions, types and other names inside each file. Shortcut: s" },
      ]}
      onchange={(v) => (explore.symbols = v === "symbols")}
    />
    <label class="select"
      ><span>Colour by</span><select bind:value={explore.colour}>
        {#each coloursOf(cb) as c (c.value)}<option value={c.value}>{c.title}</option>{/each}
      </select></label
    >
    <button type="button" class="ghost" class:on={explore.path} aria-pressed={explore.path} onclick={() => (explore.path ? explore.closePath() : explore.openPath(file))}><Icon n="route" /><span>Path</span></button>
    <div class="anchor">
      <button type="button" class="ghost" class:on={shown.hidden > 0} aria-expanded={explore.panel} aria-haspopup="dialog" onclick={() => (explore.panel = !explore.panel)}
        ><Icon n="filter" /><span>Filter</span>{#if shown.hidden}<b class="badge">{shown.hidden}</b>{/if}</button
      >
      <Popover open={explore.panel} onclose={() => (explore.panel = false)} class="fpanel" label="Filter"><Filters {cb} {facets} {shown} /></Popover>
    </div>
  </div>

  <div class="ebody">
    <Layers {cb} {scene} />
    <section class="emap" aria-label="Map" bind:clientHeight={h}>
      <MapView {cb} {scene} {aim} {pins} {onpick} inset={drawer} />
      {#if shown.files === 0}
        <div class="empty">
          <p>The filter hides every file.</p>
          <button type="button" class="btn" onclick={() => (explore.hidden = {})}>Show everything</button>
        </div>
      {/if}
      {#if explore.code}
        <div class="drawer" style:height="{drawer}px"><CodeView {cb} place={explore.code} onclose={() => (explore.code = null)} /></div>
      {/if}
    </section>
    <Side {cb} {scene} {isHidden} {chain} {steps} {step} {two} onstep={walkTo} />
  </div>
</div>
