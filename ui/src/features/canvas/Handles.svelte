<script lang="ts">
  // Invisible anchors on every side, so an edge leaves and enters on the side that faces the other card.
  import { Handle, Position } from "@xyflow/svelte";

  const SIDES = [
    ["l", Position.Left],
    ["r", Position.Right],
    ["t", Position.Top],
    ["b", Position.Bottom],
  ] as const;
</script>

{#each SIDES as [id, position] (id)}
  <Handle type="source" id="s-{id}" {position} isConnectable={false} class="cairn-handle" />
  <Handle type="target" id="t-{id}" {position} isConnectable={false} class="cairn-handle" />
{/each}
