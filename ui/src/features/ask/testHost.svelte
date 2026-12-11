<script lang="ts">
  import { Workspace, provideWorkspace } from "../../lib/workspace";
  import Route from "./Route.svelte";
  let { ws }: { ws: Workspace } = $props();
  // svelte-ignore state_referenced_locally
  provideWorkspace(ws);
</script>

<Route />
