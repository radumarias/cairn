<script lang="ts">
  import { atlasHref, go, stopHref } from "../../lib/atlas/address";
  import type { Hit } from "../../lib/atlas/camera";
  import type { Chapter, Codebase, Place, Stop } from "../../lib/atlas/codebase";
  import { partingOf, stepsOf } from "../../lib/atlas/diagrams/flow";
  import Flow from "../../lib/atlas/diagrams/Flow.svelte";
  import Near from "../../lib/atlas/diagrams/Near.svelte";
  import Picture from "../../lib/atlas/diagrams/Picture.svelte";
  import { explore } from "../../lib/atlas/explore.svelte";
  import { allOf, reach } from "../../lib/atlas/links";
  import { progress } from "../../lib/atlas/progress.svelte";
  import type { Scene } from "../../lib/atlas/scene";
  import { session, type StageView } from "../../lib/atlas/session.svelte";
  import CodeView from "../../lib/atlas/ui/CodeView.svelte";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import MapView from "../../lib/atlas/ui/MapView.svelte";
  import Seg from "../../lib/atlas/ui/Seg.svelte";
  import Banner from "./Banner.svelte";
  import Drawing from "./drawings/Drawing.svelte";
  import { onStageResult, pickOnStage, quizOf } from "./quiz";
  import StackStop from "./StackStop.svelte";
  import { byFile } from "./trail";
  import { codeOf, drawnAt, middleOf, stopFrom, type DiagramKind, type Walk } from "./view";

  /** What stands beside a lesson: a drawing, the map or the code. */
  interface Props {
    cb: Codebase;
    chapter: Chapter;
    stop: Stop;
    /** Where the stop is in its chapter; on another way of a flow, where the step is in that. */
    at: number;
    walk: Walk | null;
    view: StageView;
    diagram: DiagramKind | null;
    /** The reader has to find the file first. */
    locked: boolean;
    onshow: (place: Place) => void;
  }
  let { cb, chapter, stop, at, walk, view, diagram, locked, onshow }: Props = $props();

  const kind = $derived(stop.question?.kind);
  const z = $derived(quizOf(stop.id));
  const picking = $derived(z.picking && !z.done);
  const result = $derived(onStageResult(stop));
  /** An answer is being looked for on the map: nothing may give it away. */
  const findFile = $derived(kind === "file" && (picking || locked));
  /** The overview leaves the question out, and the map waits for its answer all the same. */
  const unasked = $derived(locked && (z.wrong !== null || progress.depth === "overview"));
  const answeredHere = $derived(
    z.done && ((kind === "line" && view === "code" && !session.code) || (kind === "file" && view === "map") || (kind === "part" && view === "diagram")),
  );

  const views = $derived([
    { value: "diagram", title: "Diagram", icon: "diagram", off: locked || !diagram, tip: "Shortcut: d" },
    { value: "map", title: "Map", icon: "map", tip: "Shortcut: m" },
    { value: "code", title: "Code", icon: "code", off: locked || !codeOf(stop), tip: "Shortcut: c" },
  ] as const);

  // ---- the map

  const shown = $derived(allOf(cb));
  const reached = $derived.by(() => {
    const s = cb.symbol(stop.reach_of);
    return s ? reach(cb, shown, { file: s.file, symbol: s.i }) : null;
  });
  const indexOf = (path: string) => cb.file(path)?.i;
  const files = $derived(stop.parts.flatMap((p) => indexOf(p.file) ?? []));
  /** The files that answer the question, once it is over. */
  const found = $derived(z.done && kind === "file" ? (result?.right ?? []).flatMap((p) => indexOf(String(p)) ?? []) : null);
  const scene = $derived<Scene>({
    shown,
    symbols: false,
    colour: "category",
    picking: findFile,
    result: kind === "file" && result ? { right: found, wrong: typeof result.wrong === "string" ? (indexOf(result.wrong) ?? null) : null } : null,
    focus: reached || findFile || (kind === "file" && result) ? null : files,
    distance: findFile ? null : reached,
  });
  const pins = $derived(
    findFile
      ? []
      : found
        ? found.slice(0, 5).map((file, k) => ({ file, n: k + 1 }))
        : byFile(stop.parts).flatMap(({ anchor, n }) => {
            const file = indexOf(anchor.file);
            return file === undefined ? [] : [{ file, n, label: cb.label(anchor) }];
          }),
  );
  const aim = $derived(findFile || found || !files.length ? null : reached ? { files: [...reached.keys()], close: 0.8 } : { files, close: cb.files.length < 40 ? 1.2 : 0.95 });

  function onmap(hit: Hit | null) {
    const file = hit?.type === "file" ? cb.files[hit.i] : undefined;
    if (!file) return;
    if (findFile) pickOnStage(stop, file.path);
    else onshow(stop.parts.find((p) => p.file === file.path) ?? { file: file.path, span: null });
  }
  function toExplore(file: number | undefined) {
    const f = file === undefined ? undefined : cb.files[file];
    explore.clear();
    // The whole map, with this file selected.
    if (f) explore.file(f, false);
    session.back = stop.id;
    go(atlasHref);
  }

  // ---- the code

  const place = $derived(z.done && kind === "line" && !session.code && stop.question?.at ? stop.question.at : (session.code ?? codeOf(stop)));
  const lines = $derived(kind === "line" ? (result?.right ?? []).map(Number) : []);

  // ---- the flow

  const drawn = $derived(walk && drawnAt(walk, stop, at));
  const when = $derived(walk?.flow.ways.find((w) => w.id === drawn?.way)?.when ?? []);

  function goStop(to: Stop | undefined) {
    if (to) go(stopHref(to.id));
  }
  /** Shows another way from the step at which it leaves the usual one. */
  function goWay(id: string) {
    const flow = walk?.flow;
    if (!flow || !drawn) return;
    const usual = flow.ways[0]!.id;
    // The stop itself is on another way: the usual one has stops of its own.
    if (!walk.other && drawn.way !== usual && (id === usual || id === drawn.way)) {
      if (id === usual) goStop(stopFrom(chapter, stepsOf(flow, usual), partingOf(flow, drawn.way, usual)));
      return;
    }
    session.way[flow.id] = id;
    session.wayStep = partingOf(flow, usual, id);
    session.resetStage();
  }
  function goStep(i: number) {
    if (walk?.other) {
      session.wayStep = i;
      session.resetStage();
    } else if (drawn) goStop(stopFrom(chapter, drawn.steps, i));
  }
</script>

<section class="stage" aria-label="Stage">
  <div class="stagebar">
    <button type="button" class="ghost sq railbtn" aria-label="Chapters" aria-expanded={session.rail} onclick={() => (session.rail = !session.rail)}><Icon n="list" /></button>
    <Seg label="How to look at this stop" value={view} options={views} onchange={(v) => (session.stage = v)} />
    {#if walk && drawn && view === "diagram" && diagram === "flow" && walk.flow.ways.length > 1}
      <Seg small label="What if" value={drawn.way} options={walk.flow.ways.map((w) => ({ value: w.id, title: w.title }))} onchange={goWay} />
    {/if}
    {#if view === "map" && !locked}
      <button type="button" class="ghost" onclick={() => toExplore(files[0])}><Icon n="route" /><span>Explore from here</span></button>
    {/if}
  </div>
  {#if stop.question && (picking || unasked || answeredHere)}<Banner {stop} />{/if}
  <div class="stagebody">
    {#if view === "diagram"}
      {#if diagram === "own" && stop.drawing}
        <!-- What the stops of a chapter share stays, and only changes its state. -->
        {#key chapter.drawing?.kind === stop.drawing.kind ? chapter.id : stop.id}
          <Drawing {cb} {chapter} drawing={stop.drawing} {onshow} />
        {/key}
      {:else if diagram === "picture" && cb.trail.picture}
        <Picture {cb} picture={cb.trail.picture} stops={chapter.stops} {at} read={progress.read} onstop={(i) => goStop(chapter.stops[i])} />
      {:else if diagram === "flow" && walk && drawn}
        {#if when.length}<p class="when"><span>This way when</span>{#each when as t, i (i)}<em>{t}</em>{/each}</p>{/if}
        <div class="under"><Flow flow={walk.flow} steps={drawn.steps} at={drawn.at} all={drawn.at < 0} onstep={goStep} /></div>
      {:else if diagram === "stack" && cb.trail.stack}
        <StackStop stack={cb.trail.stack} {stop} picking={picking && kind === "part"} />
      {:else}
        {@const middle = middleOf(cb, stop)}
        {#if middle}<Near {cb} file={middle.file} symbol={middle.symbol} {onshow} />{/if}
      {/if}
    {:else if view === "map"}
      <MapView {cb} {scene} {pins} {aim} onpick={onmap} />
      {#if reached && !findFile}
        <p class="legend float"><i class="k sel"></i>the file you change<i class="k d1"></i>uses it<i class="k d2"></i>one step further<i class="k d3"></i>two steps</p>
      {/if}
    {:else if picking && kind === "line" && stop.question?.at}
      <CodeView {cb} place={stop.question.at} pick onpick={(n) => pickOnStage(stop, n)} result={result && { right: [], wrong: typeof result.wrong === "number" ? result.wrong : null }} />
    {:else if place}
      <CodeView {cb} {place} result={lines.length && !session.code ? { right: lines, wrong: null } : null} onexplore={toExplore} />
    {/if}
  </div>
</section>
