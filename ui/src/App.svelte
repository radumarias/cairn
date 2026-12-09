<script lang="ts">
  import { views } from "./lib/registry";
  import { routeFor, routes } from "./lib/routes";
  import Palette from "./features/search/Palette.svelte";
  import { LiveNotice, live } from "./lib/live";

  let hash = $state(location.hash);
  const route = $derived(routeFor(hash));
  const View = $derived(views[route.id]!);
</script>

<svelte:window onhashchange={() => (hash = location.hash)} />

<header>
  <strong class="brand">Cairn</strong>
  <nav aria-label="Main">
    {#each routes as r (r.id)}
      <a href={"#" + r.path} aria-current={r.id === route.id ? "page" : undefined}>{r.label}</a>
    {/each}
  </nav>
</header>

{#key live.version}
  <Palette />
{/key}
<LiveNotice />

<main>
  {#key live.version}
    <View />
  {/key}
</main>

<style>
  header {
    display: flex;
    align-items: center;
    gap: 1.5rem;
    padding: 0.5rem 1rem;
    background: var(--surface);
    border-bottom: 1px solid var(--border);
  }
  nav { display: flex; gap: 0.25rem; flex-wrap: wrap; }
  nav a {
    padding: 0.25rem 0.75rem;
    border-radius: 0.375rem;
    color: var(--text);
    text-decoration: none;
  }
  nav a[aria-current="page"] { background: var(--accent); color: var(--accent-text); }
  main { padding: 1rem; }
</style>
