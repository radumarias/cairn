<script lang="ts">
  import { api } from "../../api/client";

  const repo = api.getRepo();
</script>

<section>
  <h2>Start here</h2>
  {#await repo}
    <p class="muted">Loading the repository summary...</p>
  {:then r}
    <h3>{r.name}</h3>
    {#if r.readme}<p>{r.readme}</p>{/if}
    <p class="muted">
      {r.stats.nodes} nodes, {r.stats.edges} edges, {r.stats.files} files. graphify {r.graphify_version}.
    </p>
  {:catch e}
    <p class="error" role="alert">Could not load the repository: {e.message}</p>
  {/await}
</section>
