<script lang="ts">
  // Test support: an edge drawn on its own, with the canvas's UI state.
  import { Position, type EdgeProps } from "@xyflow/svelte";
  import LinkEdge from "./LinkEdge.svelte";
  import type { CanvasEdge } from "./model";
  import { CanvasUi, provideCanvasUi } from "./ui.svelte";
  let { edge }: { edge: CanvasEdge } = $props();
  provideCanvasUi(new CanvasUi(() => {}));
  const flow = $derived<EdgeProps>({
    id: edge.id,
    sourceX: 0,
    sourceY: 0,
    targetX: 100,
    targetY: 50,
    sourcePosition: Position.Right,
    targetPosition: Position.Left,
    data: { edge, mark: null, label: false, width: 1 },
  } as unknown as EdgeProps);
</script>

<svg><LinkEdge {...flow} /></svg>
