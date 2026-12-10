<script lang="ts">
  // Invisible anchors on every side, so an edge leaves and enters on the side that faces the other card.
  // They are hidden from assistive tech: svelte-flow makes each a "Handle" button, and edges cannot be drawn here.
  import { Handle, Position } from "@xyflow/svelte";

  const SIDES = [
    ["l", Position.Left],
    ["r", Position.Right],
    ["t", Position.Top],
    ["b", Position.Bottom],
  ] as const;
</script>

{#each SIDES as [id, position] (id)}
  <Handle type="source" id="s-{id}" {position} isConnectable={false} class="cairn-handle" aria-hidden="true" />
  <Handle type="target" id="t-{id}" {position} isConnectable={false} class="cairn-handle" aria-hidden="true" />
{/each}
