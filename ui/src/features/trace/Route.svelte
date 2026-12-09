<script lang="ts">
  import { onMount } from "svelte";
  import { get, type Schemas } from "../../api/client";
  import { where } from "./where";
  import NodePicker from "./NodePicker.svelte";

  type Node = Schemas["Node"];
  type Trace = Schemas["Trace"];

  let from = $state<Node | null>(null);
  let to = $state<Node | null>(null);
  let directed = $state(true);
  let trace = $state<Trace | null>(null);
  let error = $state<string | null>(null);
  let seq = 0;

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

  // Deep link: `#/trace?from=<id>&to=<id>[&directed=false]` picks both ends; picks are written back.
  let linked = $state(false);
  onMount(() => {
    const params = new URLSearchParams(location.hash.split("?")[1] ?? "");
    if (params.get("directed") === "false") directed = false;
    const load = (id: string | null) =>
      id ? get("/api/node", { id }).then((d) => d.node) : Promise.resolve(null);
    Promise.all([load(params.get("from")), load(params.get("to"))]).then(
      ([a, b]) => {
        from ??= a;
        to ??= b;
      },
      (e: unknown) => (error = `could not open the linked node: ${e instanceof Error ? e.message : String(e)}`),
    ).finally(() => (linked = true));
  });

  $effect(() => {
    if (!linked || !location.hash.startsWith("#/trace")) return;
    // A throwaway value built and read here, not reactive state.
    // eslint-disable-next-line svelte/prefer-svelte-reactivity
    const p = new URLSearchParams();
    if (from) p.set("from", from.id);
    if (to) p.set("to", to.id);
    if (!directed) p.set("directed", "false");
    const h = p.size ? `#/trace?${p}` : "#/trace";
    if (h !== location.hash) history.replaceState(null, "", h);
  });

  const nodeHref = (n: Node) => `#/node?id=${encodeURIComponent(n.id)}`;
</script>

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
            <div class="edge" class:weakest={trace.weakest === i}>
              {e.source === n.id ? "→" : "←"} {e.relation} · {e.confidence}{e.score !== null ? ` (${e.score.toFixed(2)})` : ""}
              {#if e.file}<span class="muted">at {e.file}{e.line !== null ? `:${e.line}` : ""}</span>{/if}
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
  .edge {
    margin: 0.25rem 0 0.5rem 1rem;
  }
</style>
