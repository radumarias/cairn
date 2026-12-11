<script lang="ts">
  import { onDestroy } from "svelte";
  import { post, type Schemas } from "../../api/client";
  import { focusCanvas } from "../canvas/hooks.svelte";
  import { CitedSentences, nodeAt } from "../../lib/narration";
  import { useWorkspace, nodeHash } from "../../lib/workspace";
  import Settings from "../settings/Settings.svelte";

  // The shell provides the workspace; the view still works on its own without it.
  let ws: ReturnType<typeof useWorkspace> | null = null;
  try {
    ws = useWorkspace();
  } catch {
    ws = null;
  }

  let question = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let result = $state<Schemas["Answer"] | null>(null);
  let showSettings = $state(false);
  let ctl: AbortController | null = null;
  onDestroy(() => ctl?.abort());

  const MESSAGES: Record<Schemas["AnswerOutcome"], string> = {
    answered: "The agent gave no answer. The matching part of the graph is below.",
    no_agent: "No local agent is ready, so here is the part of the graph that matches. Open Settings to pick or sign in to an agent.",
    nothing_retrieved: "Nothing in the graph matched that question. Try other words, such as a name from the code.",
    no_source: "Some nodes matched but none has source that can be read.",
    not_in_graph: "The agent read the matching code and says it does not hold the answer.",
    agent_failed: "The agent could not be run or did not answer. The matching part of the graph is below.",
    no_cited_sentence: "The agent answered without citing the code, so the answer is not shown. The matching part of the graph is below.",
  };

  async function ask(e: SubmitEvent) {
    e.preventDefault();
    const q = question.trim();
    if (!q) return;
    ctl?.abort();
    const mine = new AbortController();
    ctl = mine;
    busy = true;
    error = null;
    result = null;
    try {
      result = await post("/api/ask", { question: q }, { signal: mine.signal });
    } catch (err) {
      if (mine.signal.aborted) return;
      error = err instanceof Error ? err.message : "could not ask";
    } finally {
      if (!mine.signal.aborted) busy = false;
    }
  }

  /** A citation opened: select the node that holds that line and bring it into view. */
  function onCite(c: Schemas["Citation"]) {
    const node = result ? nodeAt(result.subgraph.nodes, c.file, c.line) : null;
    if (!node || !ws) return;
    ws.select(node.id);
    focusCanvas([node.id]);
  }

  function focusAll() {
    if (!result) return;
    focusCanvas(result.subgraph.nodes.map((n) => n.id));
  }
</script>

<section class="ask">
  <div class="head">
    <h2>Ask</h2>
    <button type="button" class="gear" aria-label="Settings" aria-expanded={showSettings} onclick={() => (showSettings = !showSettings)}>⚙</button>
  </div>
  {#if showSettings}<Settings />{/if}

  <form onsubmit={ask}>
    <label for="ask-q">Ask about this repository</label>
    <textarea id="ask-q" rows="2" bind:value={question} placeholder="Where does a put request end up?"></textarea>
    <button type="submit" disabled={busy || !question.trim()}>{busy ? "Asking..." : "Ask"}</button>
  </form>

  {#if error}<p role="alert" class="error">{error}</p>{/if}
  {#if busy}<p class="muted" role="status">Reading the code...</p>{/if}

  {#if result}
    {#if result.answer && result.outcome === "answered"}
      <div class="answer" aria-label="Answer">
        <CitedSentences narration={result.answer} oncite={onCite} />
      </div>
    {:else}
      <p class="muted" role="status">{MESSAGES[result.outcome]}</p>
    {/if}
    {#if result.subgraph.nodes.length}
      <h3>Matching code <button type="button" class="link" onclick={focusAll}>show on the map</button></h3>
      <ul>
        {#each result.subgraph.nodes as n (n.id)}
          <li><a href={nodeHash(n.id)}>{n.label}</a> <span class="muted">{n.file ?? ""}{n.span ? `:${n.span.start}` : ""}</span></li>
        {/each}
      </ul>
    {/if}
  {/if}
</section>

<style>
  .head { display: flex; align-items: center; gap: var(--space-2, 8px); }
  .gear { background: transparent; border: 0; cursor: pointer; font-size: 1.1em; color: inherit; }
  form { display: grid; gap: var(--space-2, 8px); margin: var(--space-3, 12px) 0; }
  textarea { font: inherit; }
  .muted { color: var(--muted, inherit); }
  .error { color: var(--danger, inherit); }
  .link { background: none; border: 0; color: var(--accent, inherit); cursor: pointer; font: inherit; text-decoration: underline; }
</style>
