<script lang="ts">
  import { homeHref, parseAddress, type Page } from "../../lib/atlas/address";
  import { session } from "../../lib/atlas/session.svelte";
  import Loaded from "../../lib/atlas/ui/Loaded.svelte";
  import End from "./End.svelte";
  import Home from "./Home.svelte";
  import Lesson from "./Lesson.svelte";
  import Sheet from "./Sheet.svelte";

  const HOME: Page = { page: "home" };
  const here = (): Page => parseAddress(location.hash) ?? HOME;
  const idOf = (p: Page) => ("id" in p ? (p.id ?? "") : "");
  const isRoute = (p: Page) => p.page === "end" && !!p.route;
  /** A stop goes by its id, which its question goes by too. */
  const nameOf = (p: Page) => (p.page === "stop" ? p.id : `${p.page}${isRoute(p) ? " route" : ""} ${idOf(p)}`);

  const first = here();
  let page = $state.raw<Page>(first);
  const id = $derived(idOf(page));
  session.arrive(nameOf(first));

  let root = $state<HTMLElement>();
  function onhashchange() {
    const to = parseAddress(location.hash);
    // Another view is about to take the place of this one.
    if (!to || to.page === "atlas" || to.page === "flows") return;
    session.arrive(nameOf(to));
    page = to;
    if (to.page !== "stop") root?.closest(".ws-canvas")?.scrollTo?.(0, 0);
  }
</script>

<svelte:window {onhashchange} />

{#snippet missing(what: string)}
  <div class="page">
    <h1>There is no such {what}</h1>
    <p>It may have moved, or the code it was about is gone.</p>
    <p><a class="btn" href={homeHref}>All chapters</a></p>
  </div>
{/snippet}

<div class="learn" bind:this={root}>
  <Loaded page={page.page === "home" ? "learn" : page.page}>
    {#snippet children(cb)}
      {#if page.page === "stop"}
        {#if cb.stops.has(id)}<Lesson {cb} {id} />{:else}{@render missing("stop")}{/if}
      {:else if page.page === "end"}
        {@const route = isRoute(page)}
        {#if route ? cb.trail.routes.some((r) => r.id === id) : cb.chapter(id)}{#key nameOf(page)}<End {cb} {id} {route} />{/key}{:else}{@render missing(route ? "route" : "chapter")}{/if}
      {:else if page.page === "sheet"}
        {#if cb.chapter(id)}{#key id}<Sheet {cb} {id} />{/key}{:else}{@render missing("chapter")}{/if}
      {:else}
        <Home {cb} />
      {/if}
    {/snippet}
  </Loaded>
</div>

<style>
  .learn { display: contents; }
</style>
