<script lang="ts">
  import { provideWorkspace, type Workspace, type WorkspaceData } from "../../../lib/workspace";
  import FilterBar from "./FilterBar.svelte";
  let { ws, data }: { ws: Workspace; data: WorkspaceData } = $props();
  // svelte-ignore state_referenced_locally
  provideWorkspace(ws);
</script>

<FilterBar {data} />
