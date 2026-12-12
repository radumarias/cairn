<script lang="ts">
  // Test support: a workspace around the side panel's scope and file views.
  import { provideWorkspace, type Workspace, type WorkspaceData } from "../lib/workspace";
  import FilesTab from "./FilesTab.svelte";
  import ScopeInfo from "./ScopeInfo.svelte";
  let { ws, data, part }: { ws: Workspace; data: WorkspaceData; part: "info" | "files" } = $props();
  // svelte-ignore state_referenced_locally
  provideWorkspace(ws);
</script>

{#if part === "info"}<ScopeInfo {data} />{:else}<FilesTab {data} />{/if}
