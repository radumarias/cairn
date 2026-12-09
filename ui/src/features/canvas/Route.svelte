<script lang="ts">
  // The card canvas: the default view of the workspace. See README.md in this folder.
  import { SvelteFlowProvider } from "@xyflow/svelte";
  import type { CanvasProps } from "../../lib/workspace";
  import { CanvasData, type CanvasApi } from "./data";
  import Flow from "./Flow.svelte";

  interface Props extends CanvasProps {
    /** The reads behind the cards; tests pass a fake. */
    api?: CanvasApi;
  }
  let { workspace, api }: Props = $props();
  // svelte-ignore state_referenced_locally
  const data = new CanvasData(api);
</script>

<SvelteFlowProvider>
  <Flow {workspace} {data} />
</SvelteFlowProvider>
