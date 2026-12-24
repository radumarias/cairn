<script lang="ts">
  import { stopHref } from "../../../lib/atlas/address";
  import type { Place } from "../../../lib/atlas/codebase";
  import { plural } from "../../../lib/atlas/labels";
  import { bare } from "../../../lib/atlas/text";
  import Prose from "../../../lib/atlas/ui/Prose.svelte";
  import Seg from "../../../lib/atlas/ui/Seg.svelte";
  import type { PlugData } from "./data";
  import Head from "./Head.svelte";
  import type { DrawingProps } from ".";

  /** A trait and what fills it in, with an open place for the next one. */
  let { cb, drawing, onshow }: DrawingProps = $props();
  const d = $derived(drawing.data as PlugData);

  let picked = $state(0);
  let method = $state<number | null>(null);
  let w = $state(0);
  const t = $derived(d.traits[picked]!);
  const name = $derived(cb.label(t.of));
  const kind = $derived(cb.symbol(t.of.node)?.kind ?? "trait");
  const also = $derived(t.also ?? []);
  /** The cards at the bottom; the last one may be the open place. */
  const n = $derived(t.impls.length + (t.next ? 1 : 0));
  const slim = $derived(w < 560);
  const middle = $derived((i: number) => ((i + 0.5) * w) / n);

  function where(at: Place | null | undefined): string {
    if (method === null || !at?.span) return "";
    return at.span.end > at.span.start ? `lines ${at.span.start} to ${at.span.end}` : `line ${at.span.start}`;
  }
</script>

<Head title={`\`${kind} ${name}\` is ${t.text}`} text={method === null ? "Everything below fills in the same few methods. Click a method to see where each one does it." : `Where each one fills in \`${t.methods[method]!.name}\`.`}>
  {#if d.traits.length > 1}
    <Seg
      small
      label="Trait"
      value={String(picked)}
      options={d.traits.map((q, i) => ({ value: String(i), title: cb.label(q.of) }))}
      onchange={(v) => {
        picked = Number(v);
        method = null;
      }}
    />
  {/if}
</Head>
<div class="plug" bind:clientWidth={w}>
  <div class="tcard">
    <button type="button" class="tname" onclick={() => onshow(t.of)}><span>{kind}</span><code>{name}</code></button>
    {#each t.methods as m, i (m.name)}
      <button type="button" class="tm" class:on={method === i} aria-pressed={method === i} title={bare(m.text)} onclick={() => (method = method === i ? null : i)}><code>{m.name}</code><span><Prose text={m.text} /></span></button>
    {/each}
  </div>
  {#if !slim}
    <svg width={w} height="54" aria-hidden="true">
      <path class="tri" d="M{w / 2} 1l9 13h-18z" />
      <path d="M{w / 2} 14V32" />
      {#each { length: n }, i (i)}<path class:dash={i >= t.impls.length} d="M{w / 2} 32H{middle(i)}V54" />{/each}
    </svg>
  {/if}
  <div class="impls" style:grid-template-columns={slim ? "1fr" : `repeat(${n}, minmax(0, 1fr))`}>
    {#each t.impls as q (q.title)}
      {@const f = cb.file(q.at.file)}
      {@const at = method === null ? null : q.fills[method]}
      <button type="button" class="impl" onclick={() => onshow(at ?? q.at)}><strong>{q.title}</strong><code>{f?.name ?? q.at.file}</code><span>{where(at) || (f ? plural(f.lines, "line") : "")}</span></button>
    {/each}
    {#if t.next}
      <div class="impl open">
        <strong>{t.next.title}?</strong><span>{#if t.next.stop && cb.stops.has(t.next.stop)}<a class="link" href={stopHref(t.next.stop)}>{t.next.text}</a>{:else}{t.next.text}{/if}</span>
      </div>
    {/if}
  </div>
  {#if also.length}
    <p class="small">
      In the same folder {#each also as q, i (q)}{i ? " and " : ""}<code>{q}</code>{/each}
      {also.length > 1 ? "fill it in too. They stand" : "fills it in too. It stands"} in where there is nothing real to run.
    </p>
  {/if}
</div>
