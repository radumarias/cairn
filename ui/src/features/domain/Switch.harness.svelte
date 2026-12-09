<script lang="ts">
  import { provideWorkspace, type Workspace } from "../../lib/workspace";
  import DomainSwitch from "./DomainSwitch.svelte";
  let { ws }: { ws: Workspace } = $props();
  // svelte-ignore state_referenced_locally
  provideWorkspace(ws);
</script>

<DomainSwitch />
