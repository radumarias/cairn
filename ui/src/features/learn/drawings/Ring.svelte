<script lang="ts">
  import { plural, relationVerb } from "../../../lib/atlas/labels";
  import Seg from "../../../lib/atlas/ui/Seg.svelte";
  import type { RingData } from "./data";
  import Head from "./Head.svelte";
  import { compare, pairId, type Kind, type Pair } from "./ring";
  import type { DrawingProps } from ".";

  /** The big picture held against the code: the same boxes, with every link that the graph found between them. */
  let { cb, drawing, onshow }: DrawingProps = $props();
  const d = $derived(drawing.data as RingData);
  const boxes = $derived(new Map(cb.trail.picture!.boxes.map((b) => [b.id, b])));
  /** Around the ring; a box that the drawing does not name comes last. */
  const order = $derived([...new Set([...d.order.filter((id) => boxes.has(id)), ...boxes.keys()])]);
  const pairs = $derived(compare(cb));
  /** What the picture does not show and the code has the most of. */
  const top = $derived(pairs.find((p) => p.kind === "code")?.id ?? pairs[0]?.id);

  let ring = $state(true);
  let chosen = $state<string | null>(null);
  let hot = $state<string | null>(null);
  const shown = $derived(pairs.filter((p) => (ring ? p.kind !== "touch" : p.drawn)));
  const current = $derived(pairs.find((p) => p.id === (hot ?? chosen ?? (ring ? top : d.first && pairId(...d.first)))) ?? shown[0]);
  const count = (k: Kind) => pairs.filter((p) => p.kind === k).length;

  const are = (n: number) => (n === 1 ? "is" : "are");

  let w = $state(0);
  let room = $state(0);
  const slim = $derived(w > 0 && w < 560);
  const h = $derived(Math.max(330, room));
  const unit = $derived(w / 6);
  const rows = $derived(1 + Math.max(0, ...[...boxes.values()].map((b) => b.row)));
  const GAP = 10;
  const tall = $derived(Math.min(46, (h - GAP * (rows - 1)) / rows));

  /** The middle and the size of a box: on the ring, or where the picture has it. */
  const spots = $derived(
    new Map(
      order.map((id, i) => {
        const b = boxes.get(id)!;
        if (!ring) return [id, { x: (b.column + b.width / 2) * unit, y: b.row * (tall + GAP) + tall / 2, w: b.width * unit - 8, h: tall }];
        const size = { w: Math.min(124, w / 5.4), h: 40 };
        const turn = (i / order.length) * 2 * Math.PI;
        return [id, { x: w / 2 + Math.sin(turn) * (w / 2 - size.w / 2 - 2), y: h / 2 - Math.cos(turn) * (h / 2 - size.h / 2 - 2), ...size }];
      }),
    ),
  );
  /** A line that is drawn to the middle of the ring as it goes. */
  function curve(p: Pair): string {
    const a = spots.get(p.a)!;
    const b = spots.get(p.b)!;
    const mx = (a.x + b.x) / 2;
    const my = (a.y + b.y) / 2;
    return `M${a.x} ${a.y}Q${mx + (w / 2 - mx) * 0.42} ${my + (h / 2 - my) * 0.42} ${b.x} ${b.y}`;
  }
  /** In the picture: where the two boxes meet, or the line between them when they are more than a row apart. */
  function seam(p: Pair) {
    const [hi, lo] = [boxes.get(p.a)!, boxes.get(p.b)!].sort((a, b) => a.row - b.row) as [(typeof cb.trail.picture & object)["boxes"][number], (typeof cb.trail.picture & object)["boxes"][number]];
    const far = lo.row - hi.row > 1;
    const x = ((Math.max(hi.column, lo.column) + Math.min(hi.column + hi.width, lo.column + lo.width)) / 2) * unit;
    return { x, y: (hi.row + (far ? 1.5 : 1)) * (tall + GAP) - GAP / 2, far, from: hi.row * (tall + GAP) + tall, to: lo.row * (tall + GAP) };
  }
  const title = (id: string) => boxes.get(id)?.title ?? id;

  // A blank at the end of a block would be dropped.
  const SPACE = " ";
  const SAY: Record<Kind, string> = { both: "in both", code: "only in the code", why: "only in the drawing", touch: "they touch, with no link" };

  function turn(v: "drawn" | "code") {
    ring = v === "code";
    chosen = hot = null;
  }
</script>

<Head
  title={ring ? "What the code says" : "What somebody drew"}
  text={ring ? `${plural(count("both"), "pair")} ${are(count("both"))} in both, ${count("code")} ${are(count("code"))} only in the code.` : "The number between two boxes is how many links the code has there."}
>
  <Seg small label="Which one" value={ring ? "code" : "drawn"} options={[{ value: "drawn", title: "The drawing" }, { value: "code", title: "The code" }]} onchange={turn} />
</Head>
<div class="ring" class:slim bind:clientWidth={w} bind:clientHeight={room}>
  {#if slim}
    <ol class="pairs">
      {#each [...shown].sort((a, b) => b.n - a.n) as p (p.id)}
        <li>
          <button type="button" class="g-{p.kind}" class:on={p === current} aria-pressed={p === current} onclick={() => (chosen = p.id)}
            ><span>{title(p.a)} and {title(p.b)}</span><b>{p.n || "none"}</b><i style:width="{(100 * p.n) / Math.max(1, pairs[0]!.n)}%"></i></button
          >
        </li>
      {/each}
    </ol>
  {:else if w > 0}
    {#key ring}
      <svg width={w} height={h} aria-hidden="true">
        {#each shown as p (p.id)}
          {#if ring}
            <!-- The lines are for the pointer; the list below them is for the keyboard. -->
            <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
            <g class="ln2 g-{p.kind}" class:on={p === current} class:off={current && p !== current}>
              <path d={curve(p)} stroke-width={p.n ? 1.2 + Math.sqrt(p.n) * 0.62 : 1.5} />
              <path class="hit2" d={curve(p)} onpointerenter={() => (hot = p.id)} onpointerleave={() => (hot = null)} onclick={() => (chosen = p.id)} />
            </g>
          {:else}
            {@const s = seam(p)}
            {#if s.far}<line class="reach2" x1={s.x} x2={s.x} y1={s.from} y2={s.to} />{/if}
          {/if}
        {/each}
      </svg>
    {/key}
    {#each order as id (id)}
      {@const s = spots.get(id)!}
      <div class="rb" class:ext={boxes.get(id)?.outside} class:on={current?.a === id || current?.b === id} style:width="{s.w}px" style:height="{s.h}px" style:transform="translate({(s.x - s.w / 2).toFixed(1)}px, {(s.y - s.h / 2).toFixed(1)}px)"><span>{title(id)}</span></div>
    {/each}
    {#if ring}
      <select class="pairpick" aria-label="Two boxes to look at" value={current?.id} onchange={(e) => (chosen = e.currentTarget.value)}>
        {#each shown as p (p.id)}<option value={p.id}>{title(p.a)} and {title(p.b)}, {SAY[p.kind]}</option>{/each}
      </select>
    {:else}
      {#each shown as p (p.id)}
        {@const s = seam(p)}
        <button type="button" class="seam g-{p.kind}" class:on={p === current} style:left="{s.x}px" style:top="{s.y}px" aria-label="{title(p.a)} and {title(p.b)}: {plural(p.n, 'link')}" onclick={() => (chosen = p.id)}>{p.n}</button>
      {/each}
    {/if}
  {/if}
</div>
{#if current}
  <div class="said2 g-{current.kind}">
    <p><strong>{title(current.a)} and {title(current.b)}</strong> <em>{SAY[current.kind]}</em></p>
    {#each current.ways as v (v.from)}
      <p class="way2">
        {title(v.from)} to {title(v.to)}: <strong>{plural(v.n, "link")}</strong>, {v.relations.map(([r, n]) => `${relationVerb(r)} ${n}`).join(", ")}.
        {#each v.first as at (at.file)}<button type="button" class="link" onclick={() => onshow(at)}><code>{cb.spot(at)}</code></button>{SPACE}{/each}
      </p>
    {:else}
      <p class="way2">{current.why ? `Real, but not a link between two names in the code: ${current.why}.` : "They sit on top of each other in the drawing, and nothing in one names anything in the other."}</p>
    {/each}
  </div>
{/if}
<p class="legend"><i class="k both"></i>in both<i class="k code2"></i>only in the code<i class="k why2"></i>only in the drawing</p>
