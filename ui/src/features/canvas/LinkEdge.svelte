<script lang="ts">
  import { BaseEdge, EdgeLabel, getBezierPath, type EdgeProps } from "@xyflow/svelte";
  import type { EdgeMark } from "./hooks.svelte";
  import { edgeLabel, type CanvasEdge } from "./model";
  import { useCanvasUi } from "./ui.svelte";

  type Data = { edge: CanvasEdge; mark: EdgeMark | null; label: boolean; full?: boolean; width: number };
  let { id, sourceX, sourceY, targetX, targetY, sourcePosition, targetPosition, data: raw }: EdgeProps = $props();
  const data = $derived(raw as Data);
  const ui = useCanvasUi();

  const geo = $derived(getBezierPath({ sourceX, sourceY, targetX, targetY, sourcePosition, targetPosition }));
  const e = $derived(data.edge);
  const lit = $derived(ui.hover !== null && (ui.hover === e.source || ui.hover === e.target));
  const dim = $derived((ui.hover !== null && !lit) || !!data.mark?.dim);
  const conf = $derived(e.confidence.toLowerCase());
  const base = $derived(data.full ? `${edgeLabel(e)} · ${conf}` : edgeLabel(e));
  // A link between two repositories says so; `same_type_as` has no direction.
  const text = $derived(e.crossing ? `across repositories · ${base}` : base);
  const title = $derived(
    `${e.crossing ? "Across repositories: " : ""}${e.relations.map((r) => `${r.relation} ${r.count} (${r.confidence.toLowerCase()})`).join(", ")}`,
  );
  const marker = $derived(
    e.association ? undefined : lit ? "url(#cairn-arrow-lit)" : conf === "ambiguous" ? "url(#cairn-arrow-warn)" : "url(#cairn-arrow)",
  );
</script>

<BaseEdge
  {id}
  path={geo[0]}
  class="cairn-edge {conf} {e.crossing ? 'crossing' : ''} {e.association ? 'association' : ''} {lit ? 'lit' : ''} {dim ? 'dim' : ''} {data.mark?.tone ? `tone-${data.mark.tone}` : ''}"
  style="stroke-width: {lit ? data.width + 0.75 : data.width}px"
  markerEnd={marker}
  interactionWidth={0}
/>
{#if data.label || lit}
  <EdgeLabel x={geo[1]} y={geo[2]} class="cairn-edge-label {conf} {e.crossing ? 'crossing' : ''} {lit ? 'lit' : ''} {dim ? 'dim' : ''}" title={title}>
    {text}
  </EdgeLabel>
{/if}
