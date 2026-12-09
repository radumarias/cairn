<script lang="ts">
  import { provideWorkspace, type Workspace } from "../../lib/workspace";
  import type { TourApi } from "./api";
  import TourTab from "./TourTab.svelte";
  let { ws, api }: { ws: Workspace; api: TourApi } = $props();
  // svelte-ignore state_referenced_locally
  provideWorkspace(ws);
</script>

<TourTab {api} />
