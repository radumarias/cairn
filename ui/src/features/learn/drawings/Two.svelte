<script lang="ts">
  import type { TrailFlow } from "../../../lib/atlas/codebase";
  import Flow from "../../../lib/atlas/diagrams/Flow.svelte";
  import { stepsOf } from "../../../lib/atlas/diagrams/flow";
  import { Play } from "../../../lib/atlas/diagrams/play.svelte";
  import PlayButton from "../../../lib/atlas/diagrams/PlayButton.svelte";
  import Icon from "../../../lib/atlas/ui/Icon.svelte";
  import Seg from "../../../lib/atlas/ui/Seg.svelte";
  import type { PlayData } from "./data";
  import Head from "./Head.svelte";
  import type { DrawingProps } from ".";

  /** One small flow that can go two ways, with something to count on the way. */
  let { drawing, onshow }: DrawingProps = $props();
  const d = $derived(drawing.data as PlayData);

  let chosen = $state("");
  let at = $state(0);
  const way = $derived(d.ways.find((w) => w.id === chosen) ?? d.ways[0]!);
  // The same shape as a flow of the trail, so the same drawing draws it.
  const flow = $derived<TrailFlow>({
    id: "",
    title: way.heading,
    ask: "",
    author: "written",
    actors: d.actors.map((a) => ({ id: a.id, title: a.title, words: [] })),
    steps: d.steps.map((s) => ({ id: s.id, from: s.from, to: s.to, returns: s.returns ?? false, message: s.message, title: "", body: [s.text], deep: [], at: s.at, purpose: null })),
    ways: d.ways.map((w) => ({ id: w.id, title: w.title, when: [], steps: w.steps })),
    phases: [],
    comparisons: [],
  });
  const steps = $derived(stepsOf(flow, way.id));
  const step = $derived(steps[at]);
  const count = $derived(steps.slice(0, at + 1).reduce((n, s) => way.counts[s.id] ?? n, 0));

  const play = new Play(
    () => at,
    () => steps.length,
    (i) => (at = i),
    1900,
  );
  function to(i: number) {
    play.stop();
    at = i;
  }
  /** The other way begins where the two part. */
  function choose(id: string) {
    const other = stepsOf(flow, id);
    const same = steps.findIndex((s, i) => s.id !== other[i]?.id);
    play.stop();
    chosen = id;
    at = Math.min(at, same < 0 ? other.length - 1 : Math.max(0, same - 1));
  }
</script>

<Head title={way.heading} text={step?.body[0] ?? ""}>
  <Seg small label={d.choice} value={way.id} options={d.ways.map((w) => ({ value: w.id, title: w.title }))} onchange={choose} />
</Head>
<div class="twof"><Flow {flow} {steps} {at} onstep={to} /></div>
<div class="ctl">
  <button type="button" class="ghost sq" aria-label="Step back" disabled={at === 0} onclick={() => to(at - 1)}><Icon n="left" /></button>
  <PlayButton {play} />
  <button type="button" class="ghost sq" aria-label="Next step" disabled={at >= steps.length - 1} onclick={() => to(at + 1)}><Icon n="right" /></button>
  {#if step?.at}{@const place = step.at}<button type="button" class="link" onclick={() => onshow(place)}><Icon n="code" s={14} />See the code of this step</button>{/if}
  <p class="count" aria-live="polite">{d.count}: <strong>{count}</strong></p>
</div>
