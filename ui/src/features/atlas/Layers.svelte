<script lang="ts">
  import type { Codebase } from "../../lib/atlas/codebase";
  import { explore } from "../../lib/atlas/explore.svelte";
  import { ageName, plural } from "../../lib/atlas/labels";
  import { toggled } from "../../lib/atlas/links";
  import type { Scene } from "../../lib/atlas/scene";
  import Icon from "../../lib/atlas/ui/Icon.svelte";

  /** The list of layers, and what the colours on the map mean just now. */
  let { cb, scene }: { cb: Codebase; scene: Scene } = $props();

  const shown = $derived(scene.shown);
  const layers = $derived(cb.layers.filter((l) => l.files.length));
  const selected = $derived(explore.selected?.type === "layer" ? explore.selected.i : null);
  const title = (i: number | null) => (i === null ? "" : (cb.layers[i]?.title ?? ""));

  /** The mark in the style sheet, and what it means. */
  const key = $derived.by((): [mark: string, text: string][] => {
    if (scene.ahead)
      return [
        ["sel", "You start here"],
        ["w1", "One step away"],
        ["w2", "Two steps"],
        ["w3", "Further"],
      ];
    if (scene.pair)
      return [
        ["uses", `${title(selected)} uses ${title(explore.pair)}`],
        ["used", `${title(explore.pair)} uses ${title(selected)}`],
      ];
    if (scene.distance)
      return [
        ["sel", "The change"],
        ["d1", "Uses it"],
        ["d2", "One step further"],
        ["d3", "Two steps further"],
      ];
    if (scene.chain) return [];
    if (scene.selected) {
      const links: [string, string][] = [
        ["uses", "It uses"],
        ["used", "Uses it"],
      ];
      return scene.selected.type === "layer" ? links : [["sel", "Selected"], ...links];
    }
    if (explore.colour === "level")
      return [
        ["l3", "Complex"],
        ["l2", "Moderate"],
        ["l1", "Simple"],
      ];
    if (explore.colour === "age")
      return [
        ["l3", ageName(0)],
        ["l2", ageName(1)],
        ["l1", ageName(2)],
      ];
    if (explore.colour === "read")
      return [
        ["l3", "In a lesson you read"],
        ["l2", "In a lesson"],
        ["l0", "In no lesson"],
      ];
    return explore.layers ? [["size", "Bar length: lines in the file"]] : [];
  });
</script>

<section class="layers" class:open={explore.layers} aria-label="Layers">
  <button type="button" class="lhead" aria-expanded={explore.layers} onclick={() => (explore.layers = !explore.layers)}><span>{plural(layers.length, "layer")}</span><Icon n="down" s={14} /></button>
  {#if explore.layers}
    <ul>
      {#each layers as l (l.i)}
        {@const off = explore.hidden.layer?.has(l.i) ?? false}
        {@const on = selected === l.i}
        {@const seen = l.files.filter((f) => shown.file[f.i]).length}
        <li class:off class:on>
          <button type="button" class="name" aria-pressed={on} title={l.summary} onclick={() => (on && !explore.path ? explore.clear() : explore.layer(l.i))}
            ><span>{l.title}</span><b>{seen === l.files.length ? "" : `${seen.toLocaleString("en")}/`}{l.files.length.toLocaleString("en")}</b></button
          >
          <button type="button" class="ghost sq" aria-label="{off ? 'Show' : 'Hide'} {l.title}" aria-pressed={!off} onclick={() => (explore.hidden = toggled(explore.hidden, "layer", l.i))}
            ><Icon n={off ? "eyeoff" : "eye"} s={15} /></button
          >
        </li>
      {/each}
    </ul>
  {/if}
  {#if key.length}
    <p class="legend">{#each key as [mark, text] (mark)}<span><i class="k {mark}"></i>{text}</span>{/each}</p>
  {/if}
</section>
