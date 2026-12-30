<script lang="ts">
  import { tick } from "svelte";
  import type { Schemas } from "../../../api/client";
  import { paintLamp } from "../lamp.svelte";
  import { bringIntoView } from "./scroll";
  import { placeStack, planStack, wireStack, wrapStack } from "./stack";

  /** The parts of the program, users above what they use. One part is selected, or one of them is the answer to a question. */
  interface Props {
    stack: Schemas["Stack"];
    selected: string | null;
    onpick: (id: string) => void;
    picking?: boolean;
    result?: { right: readonly string[] | null; wrong: string | null } | null;
  }
  let { stack, selected, onpick, picking = false, result = null }: Props = $props();

  let el = $state<HTMLElement>();
  let w = $state(0);
  let h = $state(0);
  const planned = $derived(planStack(stack));
  const plan = $derived(wrapStack(planned, w));
  const layout = $derived(placeStack(plan, w, h));
  const wires = $derived(w ? wireStack(plan, layout) : []);
  const uses = $derived(new Set(selected ? plan.uses.get(selected) : []));
  const used = $derived(new Set(selected ? plan.users.get(selected) : []));
  const now = $derived(stack.parts.find((p) => p.id === selected));

  // Arrows that follow from others are left out, so the colour of a box says that the use is direct.
  const among = (s: Set<string>, id: string) => id === selected || s.has(id);
  const lineClass = (a: string, b: string) => (picking || !selected ? "" : among(used, a) && among(used, b) ? "used" : among(uses, a) && among(uses, b) ? "uses" : "");
  function boxClass(id: string): string {
    if (picking) return result?.right?.includes(id) ? "right" : result?.wrong === id ? "wrong" : "can";
    if (id === selected) return "sel";
    return uses.has(id) ? "uses" : used.has(id) ? "used" : selected ? "off" : "";
  }
  /** Crates say what they use. Of other parts the graph can miss a link, or leave out the lesser of two. */
  const told = $derived(stack.noun === "crate");
  // The selected part comes into view, once there is a drawing to scroll.
  $effect(() => {
    const box = selected && !picking ? layout.at.get(selected) : undefined;
    if (!box || !h || layout.height <= h) return;
    const { y } = box;
    const to = y + layout.h;
    void tick().then(() => el && bringIntoView(el, y, to));
  });
  $effect(() => {
    void layout;
    paintLamp();
  });
</script>

<div class="dia stack" bind:this={el} bind:clientWidth={w} bind:clientHeight={h}>
  {#if w}
    <div class="canvas" style:height="{layout.height}px">
      <svg class="wires" width={w} height={layout.height} aria-hidden="true">
        {#each wires as l (`${l.from} ${l.to}`)}
          {@const back = l.up ? 6 : -6}
          <g class={lineClass(l.from, l.to)}><path d={l.d} /><path class="tipp" d="M{l.x - 5} {l.y + back}L{l.x} {l.y}L{l.x + 5} {l.y + back}" /></g>
        {/each}
      </svg>
      {#each stack.parts as p (p.id)}
        {@const at = layout.at.get(p.id)!}
        <button
          type="button"
          class="crate {boxClass(p.id)}"
          class:word={stack.noun === "part"}
          data-k={p.id}
          style:left="{at.x}px"
          style:top="{at.y}px"
          style:width="{layout.w}px"
          style:height="{layout.h}px"
          aria-pressed={p.id === selected}
          onclick={() => onpick(p.id)}><strong>{p.title}</strong>{#if layout.w > 120}<span>{p.summary}</span>{/if}</button
        >
      {/each}
      {#if !picking && now}
        <p class="legend">
          <i class="k sel"></i>{now.title}<i class="k uses"></i>{uses.size ? `uses ${uses.size}` : told ? "uses nothing here" : "no arrow from it"}<i class="k used"></i>{used.size ? `used by ${used.size}` : told ? "no crate uses it" : "no arrow to it"}
        </p>
      {/if}
    </div>
  {/if}
</div>
