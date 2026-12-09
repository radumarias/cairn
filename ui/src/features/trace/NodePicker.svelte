<script lang="ts">
  import { get, type Schemas } from "../../api/client";
  import { where } from "./where";

  type Node = Schemas["Node"];
  let { label, picked = $bindable(null) }: { label: string; picked: Node | null } = $props();

  let q = $state("");
  let results = $state<Node[] | null>(null);
  let error = $state<string | null>(null);

  async function search(e: Event) {
    e.preventDefault();
    if (!q.trim()) return;
    error = null;
    try {
      results = (await get("/api/search", { q: q.trim() })).nodes;
    } catch (err) {
      results = null;
      error = err instanceof Error ? err.message : "search failed";
    }
  }

  function pick(n: Node) {
    picked = n;
    results = null;
  }
</script>

<form class="picker" onsubmit={search}>
  <label>
    {label}
    <input type="search" bind:value={q} placeholder="A name or a file" />
  </label>
  <button type="submit">Search</button>
  {#if picked}
    <p>Picked: <strong>{picked.label}</strong> <span class="muted">{where(picked)}</span></p>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if results}
    {#if results.length === 0}
      <p class="muted">Nothing matches "{q}".</p>
    {:else}
      <ul aria-label="{label} candidates">
        {#each results as n (n.id)}
          <li>
            <button type="button" onclick={() => pick(n)}>
              {n.label} <span class="muted">{n.kind} · {where(n)}</span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</form>
