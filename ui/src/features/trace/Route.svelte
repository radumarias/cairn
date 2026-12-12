<script lang="ts">
  import { onMount } from "svelte";
  import { get, type Schemas } from "../../api/client";
  import { where } from "./where";
  import { crossesRepos } from "./marks";
  import NodePicker from "./NodePicker.svelte";

  type Node = Schemas["Node"];
  type Trace = Schemas["Trace"];

  let from = $state<Node | null>(null);
  let to = $state<Node | null>(null);
  let directed = $state(true);
  let trace = $state<Trace | null>(null);
  let error = $state<string | null>(null);
  let seq = 0;
  // The repositories of a system, to mark the hops that cross; none for a single repository.
  let repos = $state<Schemas["RepoEntry"][]>([]);

  $effect(() => {
    const a = from;
    const b = to;
    const d = directed;
    if (!a || !b) {
      trace = null;
      return;
    }
    const mine = ++seq;
    error = null;
    get("/api/trace", { from: a.id, to: b.id, directed: d }).then(
      (t) => {
        if (mine === seq) trace = t;
      },
      (e: unknown) => {
        if (mine !== seq) return;
        trace = null;
        error = e instanceof Error ? e.message : "trace failed";
      },
    );
  });

  // Deep link: `#/trace?from=<id>&to=<id>[&directed=false]` picks the ends; picks are written back.
  // A linked id that does not load stays in the URL, so a reload can try again.
  let linked = $state(false);
  let unresolved = $state<{ from: string | null; to: string | null }>({ from: null, to: null });
  let reading = 0;

  function urlEnds() {
    const params = new URLSearchParams(location.hash.split("?")[1] ?? "");
    return { from: params.get("from"), to: params.get("to"), directed: params.get("directed") !== "false" };
  }

  async function readLink() {
    const mine = ++reading;
    const ends = urlEnds();
    const before = { from: from?.id ?? null, to: to?.id ?? null };
    directed = ends.directed;
    const load = async (id: string | null) => (id ? (await get("/api/node", { id })).node : null);
    const [a, b] = await Promise.allSettled([load(ends.from), load(ends.to)]);
    if (mine !== reading) return;
    const failed: string[] = [];
    unresolved = { from: null, to: null };
    for (const [end, r, id] of [["from", a, ends.from], ["to", b, ends.to]] as const) {
      // The reader picked this end while the link was loading: their pick stays.
      if ((end === "from" ? from?.id : to?.id) !== (before[end] ?? undefined)) continue;
      if (r.status === "fulfilled") {
        if (r.value && (end === "from" ? from?.id : to?.id) !== r.value.id) {
          if (end === "from") from = r.value;
          else to = r.value;
        }
      } else {
        unresolved[end] = id;
        failed.push(r.reason instanceof Error ? r.reason.message : String(r.reason));
      }
    }
    if (failed.length) error = `could not open the linked node: ${failed.join("; ")}`;
    linked = true;
  }

  function onHashChange() {
    if (!location.hash.startsWith("#/trace")) return;
    const ends = urlEnds();
    // The toolbar's bare `#/trace`: keep the picks and put them back in the URL.
    if (!ends.from && !ends.to) return write();
    if (ends.from !== (from?.id ?? null) || ends.to !== (to?.id ?? null) || ends.directed !== directed) void readLink();
  }

  function write() {
    if (!linked || !location.hash.startsWith("#/trace")) return;
    // A throwaway value built and read here, not reactive state.
    // eslint-disable-next-line svelte/prefer-svelte-reactivity
    const p = new URLSearchParams();
    // A picked end replaces a linked id that did not load.
    if (from && unresolved.from) unresolved.from = null;
    if (to && unresolved.to) unresolved.to = null;
    const a = from?.id ?? unresolved.from;
    const b = to?.id ?? unresolved.to;
    if (a) p.set("from", a);
    if (b) p.set("to", b);
    if (!directed) p.set("directed", "false");
    const h = p.size ? `#/trace?${p}` : "#/trace";
    if (h !== location.hash) history.replaceState(null, "", h);
  }

  onMount(() => {
    void readLink();
    get("/api/repo").then(
      (r) => (repos = r.repos ?? []),
      () => {},
    );
  });

  $effect(() => {
    void [from, to, directed, linked];
    write();
  });

  const nodeHref = (n: Node) => `#/node?id=${encodeURIComponent(n.id)}`;
</script>

<svelte:window onhashchange={onHashChange} />

<section>
  <h2>Trace</h2>
  <p class="muted">Pick two things and see how they connect.</p>
  <NodePicker label="From" bind:picked={from} />
  <NodePicker label="To" bind:picked={to} />
  <label>
    <input type="checkbox" bind:checked={directed} />
    Follow edges in their direction only
  </label>

  {#if error}
    <p class="error" role="alert">Could not trace: {error}</p>
  {:else if trace && trace.nodes.length === 0}
    <p role="status">
      No path connects these two{directed ? " following edge direction. Try the undirected view." : "."}
    </p>
  {:else if trace}
    <ol class="chain" aria-label="Trace">
      {#each trace.nodes as n, i (i)}
        <li class="hop">
          <a href={nodeHref(n)}>{n.label}</a>
          <span class="muted">{n.kind} · {where(n)}</span>
          {#if i < trace.edges.length}
            {@const e = trace.edges[i]!}
            {@const crossing = crossesRepos(repos, n, trace.nodes[i + 1]!)}
            <div class="edge" class:weakest={trace.weakest === i} class:crossing data-crossing={crossing || undefined}>
              {e.source === n.id ? "→" : "←"} {e.relation} · {e.confidence}{e.score !== null ? ` (${e.score.toFixed(2)})` : ""}
              {#if e.file}<span class="muted">at {e.file}{e.line !== null ? `:${e.line}` : ""}</span>{/if}
              {#if crossing}<strong class="cross"> Crosses repositories</strong>{/if}
              {#if trace.weakest === i}<strong> Weakest hop</strong>{/if}
              {#if e.context}<div class="muted">{e.context}</div>{/if}
            </div>
          {/if}
        </li>
      {/each}
    </ol>
  {/if}
</section>

<style>
  .weakest {
    border-left: 3px solid orange;
    padding-left: 0.5rem;
  }
  .crossing {
    border-left: 3px solid var(--accent);
    padding-left: 0.5rem;
  }
  .weakest.crossing {
    border-left-color: orange;
  }
  .cross {
    color: var(--accent);
  }
  .edge {
    margin: 0.25rem 0 0.5rem 1rem;
  }
</style>
