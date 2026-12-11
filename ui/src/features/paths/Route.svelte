<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { httpPathsApi, type PathsApi } from "./api";
  import PathList from "./PathList.svelte";
  import Player from "./Player.svelte";
  import { Player as PlayerState } from "./playerState.svelte";
  import { parsePathsHash, pathHref } from "./url";

  let { api = httpPathsApi }: { api?: PathsApi } = $props();

  // svelte-ignore state_referenced_locally
  const player = new PlayerState(api);
  let loc = $state(parsePathsHash(location.hash));

  // The URL follows the step shown; replacing it fires no hashchange.
  player.onstep = (id, i) => {
    if (location.hash.startsWith("#/paths") && location.hash !== pathHref(id, i)) history.replaceState(history.state, "", pathHref(id, i));
  };

  function read() {
    if (!location.hash.startsWith("#/paths")) return;
    const next = parsePathsHash(location.hash);
    const openId = player.path?.id ?? null;
    if (next.id && next.id === openId && next.step !== null && next.step !== player.index) void player.goto(next.step);
    // The same path failed to open: following its link again tries again.
    else if (next.id && next.id === loc.id && !openId && !player.loading) void player.open(next.id, next.step);
    loc = next;
  }

  // Open (or close) the player when the path in the URL changes; a step change inside one path does not reload it.
  const id = $derived(loc.id);
  $effect(() => {
    const want = id;
    untrack(() => {
      if (!want) player.close();
      else if (want !== (player.opening ?? player.path?.id)) void player.open(want, loc.step);
    });
  });

  onMount(() => () => player.close());
</script>

<svelte:window onhashchange={read} onpopstate={read} />

{#if id}
  <Player {player} />
{:else}
  <PathList {api} />
{/if}
