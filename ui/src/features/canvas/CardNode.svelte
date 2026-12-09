<script lang="ts">
  import type { NodeProps } from "@xyflow/svelte";
  import CardFace from "./CardFace.svelte";
  import Handles from "./Handles.svelte";
  import type { CardMark } from "./hooks.svelte";
  import type { Card } from "./model";

  type Data = { card: Card; container: Card | null; mark: CardMark | null };
  let { data }: NodeProps & { data: Data } = $props();
</script>

<Handles />
<CardFace card={data.card} container={data.container} mark={data.mark} />
