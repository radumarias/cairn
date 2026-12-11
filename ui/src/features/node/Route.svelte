<script lang="ts">
  import { get, ApiError, type Schemas } from "../../api/client";
  import { CodeView } from "../../lib/code-view";
  import { NarrationSlot } from "../../lib/narration";
  import { groupByRelation } from "./group";

  // The workspace passes the selected node; on its own the view reads `#/node?id=`.
  let { id: given }: { id?: string | null } = $props();
  let hash = $state(location.hash);
  const id = $derived(given !== undefined ? given : new URLSearchParams(hash.split("?")[1] ?? "").get("id"));

  /** Lines of context shown around the node's span. */
  const CONTEXT = 3;

  type State =
    | { status: "empty" }
    | { status: "loading" }
    | { status: "error"; message: string; notFound: boolean }
    | {
        status: "ready";
        node: Schemas["Node"];
        sub: Schemas["Subgraph"];
        source: Schemas["SourceSlice"] | null;
        sourceError: string | null;
      };

  let vs = $state<State>({ status: "empty" });
  let cited = $state<string | null>(null);

  $effect(() => {
    const nodeId = id;
    if (!nodeId) {
      vs = { status: "empty" };
      return;
    }
    const ctl = new AbortController();
    vs = { status: "loading" };
    cited = null;
    (async () => {
      try {
        const [detail, sub] = await Promise.all([
          get("/api/node", { id: nodeId }, { signal: ctl.signal }),
          get("/api/neighbours", { id: nodeId }, { signal: ctl.signal }),
        ]);
        const node = detail.node;
        let source: Schemas["SourceSlice"] | null = null;
        let sourceError: string | null = null;
        if (node.file && node.span) {
          try {
            source = await get("/api/source", { file: node.file, start: Math.max(1, node.span.start - CONTEXT), end: node.span.end + CONTEXT }, { signal: ctl.signal });
          } catch (e) {
            if (ctl.signal.aborted) return;
            sourceError = e instanceof Error ? e.message : "could not load the code";
          }
        }
        vs = { status: "ready", node, sub, source, sourceError };
      } catch (e) {
        if (ctl.signal.aborted) return;
        vs = {
          status: "error",
          message: e instanceof Error ? e.message : "could not load the node",
          notFound: e instanceof ApiError && e.status === 404,
        };
      }
    })();
    return () => ctl.abort();
  });

  const groups = $derived(
    vs.status === "ready" ? groupByRelation(vs.node.id, vs.sub.nodes, vs.sub.edges) : [],
  );
</script>

<svelte:window onhashchange={() => (hash = location.hash)} />

<section class="node">
  {#if vs.status === "empty"}
    <h2>Node</h2>
    <p class="muted">No node selected. Pick one from the map or a search.</p>
  {:else if vs.status === "loading"}
    <p class="muted" role="status">Loading...</p>
  {:else if vs.status === "error"}
    <h2>Node</h2>
    <p role="alert" class="error">
      {vs.notFound ? "That node is not in the graph." : vs.message}
    </p>
  {:else}
    {@const node = vs.node}
    <h2>{node.label} <span class="kind">{node.kind}</span></h2>
    {#if node.signature}<pre class="signature">{node.signature}</pre>{/if}
    {#if node.doc}<p class="doc">{node.doc}</p>{/if}
    <!-- A cached explanation shows here. Selecting a node never starts the agent: the reader asks with Explain. -->
    <NarrationSlot kind="node" id={node.id} generate={false} oncite={(c) => { cited = `${c.file}:${c.line}`; }}>
      {#snippet fallbackView()}{/snippet}
    </NarrationSlot>
    {#if node.file && node.span}
      <p class="where"><code>{node.file}</code>, lines {node.span.start} to {node.span.end}</p>
      {#if vs.source}
        <CodeView
          text={vs.source.text}
          file={node.file}
          firstLine={vs.source.span.start}
          highlight={node.span}
          oncite={(c) => { cited = `${c.file}:${c.line}`; }}
        />
        {#if vs.source.span.end < node.span.end}
          <p class="muted">The code is cut short: showing lines {vs.source.span.start} to {vs.source.span.end}.</p>
        {/if}
      {:else if vs.sourceError}
        <p role="alert" class="error">Could not load the code: {vs.sourceError}</p>
      {/if}
    {:else if node.file}
      <p class="where"><code>{node.file}</code>, line unknown</p>
    {:else}
      <p class="muted">No source in this repository (an external or generated node).</p>
    {/if}

    <h3>Relationships</h3>
    {#if groups.length === 0}
      <p class="muted">This node has no relationships in the graph.</p>
    {/if}
    {#each groups as g (g.relation)}
      <h4>{g.relation}</h4>
      <ul>
        {#each g.links as l (`${l.direction}\u0000${l.otherId}\u0000${l.edge.line ?? ""}\u0000${l.edge.context ?? ""}`)}
          <li class={l.edge.confidence.toLowerCase()}>
            <span class="dir">{l.direction === "out" ? "to" : "from"}</span>
            <a href={"#/node?id=" + encodeURIComponent(l.otherId)}>{l.other?.label ?? l.otherId}</a>
            <span class="badge {l.edge.confidence.toLowerCase()}" title={l.edge.context ?? undefined}>
              {l.edge.confidence}{l.edge.confidence !== "EXTRACTED" && l.edge.score !== null ? ` ${l.edge.score.toFixed(2)}` : ""}
            </span>
          </li>
        {/each}
      </ul>
    {/each}
  {/if}
  <p class="muted" aria-live="polite">{cited ? `Cited ${cited}` : ""}</p>
</section>

<style>
  .kind { font-size: 0.75rem; font-weight: normal; color: var(--muted); border: 1px solid var(--border); border-radius: 0.25rem; padding: 0 0.4rem; }
  .signature { font-family: var(--mono); background: var(--surface); padding: 0.5rem; border-radius: 0.375rem; overflow-x: auto; }
  .error { color: var(--danger); }
  ul { list-style: none; padding: 0; margin: 0 0 0.5rem; }
  li { padding: 0.15rem 0; }
  .dir { color: var(--muted); margin-right: 0.25rem; }
  .badge { font-size: 0.7rem; padding: 0 0.4rem; border-radius: 0.25rem; margin-left: 0.4rem; border: 1px solid var(--border); }
  .badge.inferred { border-style: dashed; color: var(--accent); }
  .badge.ambiguous { border-style: dotted; color: var(--danger); }
  li.inferred a, li.ambiguous a { font-style: italic; }
</style>
