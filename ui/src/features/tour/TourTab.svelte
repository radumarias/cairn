<script lang="ts">
  import { plural } from "../canvas/model";
  import { onDestroy, untrack } from "svelte";
  import { live } from "../../lib/live";
  import { useWorkspace } from "../../lib/workspace";
  import type { TourApi } from "./api";
  import { confidenceLabel, noteOnly } from "./tour.svelte";
  import Checkpoint from "./Checkpoint.svelte";
  import { pathHref } from "../paths/url";

  let { api, tour: given }: { api?: TourApi; tour?: TourClass } = $props();
  const ws = useWorkspace();
  // One tour for the page: leaving the tab keeps the step the learner was on.
  // svelte-ignore state_referenced_locally
  const tour = given ?? shared(ws, api);
  const nodes = $derived(tour.nodes);
  const label = (id: string) => nodes[id]?.label ?? id;

  // The list is read again each time the tab is shown and when the graph changes; a path
  // that is open is read again too, and gets its canvas focus back.
  let first = true;
  $effect(() => {
    void live.version;
    untrack(() => {
      if (tour.view) {
        if (first) tour.resume();
        else void tour.refresh();
      } else void tour.load();
      first = false;
    });
  });
  onDestroy(() => tour.suspend());

  const KIND: Record<string, string> = { orientation: "Orientation", follow_request: "Follow a request", core_abstractions: "Core ideas", area_deep_dive: "Deep dive", plan: "Plan" };
  const problemsLabel = (n: number) => `${n} ${n === 1 ? "problem" : "problems"}`;
  const minutes = (steps: readonly { minutes: number }[]) => steps.reduce((n, s) => n + s.minutes, 0);

  /** The text of a step with no agent: what the graph knows about each node it is about. */
  function lines(ids: readonly string[]) {
    return ids.map((id) => nodes[id]).filter((n) => n !== undefined);
  }

</script>

<script lang="ts" module>
  import type { Workspace } from "../../lib/workspace";
  import { httpTourApi } from "./api";
  import { Tour as TourClass } from "./tour.svelte";

  let instance: { ws: Workspace; tour: TourClass } | null = null;
  function shared(ws: Workspace, api: TourApi | undefined): TourClass {
    if (api) return new TourClass(ws, api);
    if (!instance || instance.ws !== ws) instance = { ws, tour: new TourClass(ws, httpTourApi) };
    return instance.tour;
  }
</script>

{#if tour.view && tour.path}
  {@const path = tour.path}
  {@const step = tour.step}
  {@const wide = (path.problems ?? []).filter((p) => p.step == null || !path.steps.some((x) => x.id === p.step))}
  {@const notices = step ? (path.problems ?? []).filter((p) => p.step === step.id) : []}
  {@const bare = !!step && noteOnly(step)}
  <section class="player" aria-label="Tour: {path.title}">
    <header>
      <button type="button" class="ghost back" onclick={() => tour.close()}>All tours</button>
      <h2>{path.title}</h2>
      <p class="full"><a href={pathHref(path.id, tour.index)}>Open full screen</a></p>
      <p class="muted meta">{tour.done} of {path.steps.length} read · about {minutes(path.steps)} min</p>
      <div class="bar" role="group" aria-label="Steps">
        {#each path.steps as s, i (s.id)}
          <button
            type="button"
            class="seg"
            class:here={i === tour.index}
            class:seen={tour.progress[s.id] && tour.progress[s.id] !== "stale"}
            class:stale={tour.progress[s.id] === "stale"}
            aria-label="Step {i + 1}: {s.title}"
            aria-current={i === tour.index ? "step" : undefined}
            onclick={() => tour.goto(i)}
          ></button>
        {/each}
      </div>
    </header>

    {#if tour.error}<p class="alert" role="alert">{tour.error}</p>{/if}
    {#each wide as pr, i (i)}<p class="problem" role="note" data-testid="plan-problem">{pr.message}</p>{/each}

    {#if step}
      <article class="step" aria-labelledby="step-title">
        <p class="count">Step {tour.index + 1} of {path.steps.length}</p>
        <h3 id="step-title">{step.title}</h3>

        {#if tour.stale[step.id]}
          <p class="stale-note" role="status"><strong>Changed since you last read this.</strong> The code behind this step was edited, so the lesson may be out of date.</p>
        {/if}

        {#each notices as pr, i (i)}<p class="problem" role="note" data-testid="step-problem">{pr.message}</p>{/each}

        {#if step.note}
          <section class="team" aria-label="From your team">
            <h4>From your team</h4>
            <p>{step.note}</p>
          </section>
        {/if}

        {#if bare}
          <!-- The lead's note stands alone: no narration, no components. -->
        {:else}
        {#if tour.hops[tour.index]}
          {@const e = tour.hops[tour.index]!}
          <p class="hop" class:weak={e.confidence !== "EXTRACTED"} data-testid="hop">
            <span>{label(e.source)} calls {label(e.target)}</span>
            <span class="chip" class:inferred={e.confidence === "INFERRED"} class:ambiguous={e.confidence === "AMBIGUOUS"}>{confidenceLabel(e)}</span>
            {#if tour.weakest === tour.index}<span class="chip weakest">weakest hop</span>{/if}
          </p>
        {/if}

        {#if tour.narration}
          {#if tour.narrationStale}
            <p class="stale-note" role="status">This explanation was written for older code; the lines it cites may have moved.</p>
          {/if}
          <div class="text" data-testid="narration">
            {#each tour.narration.sentences as s, i (i)}
              <p>
                {s.text}
                {#each s.citations as c, j (j)}<code class="cite">{c.file}:{c.line}</code>{/each}
              </p>
            {/each}
          </div>
        {:else}
          <div class="text" data-testid="graph-text">
            {#each lines(step.focus) as n (n.id)}
              <p>
                <strong>{n.label}</strong>
                {n.summary?.text ?? n.doc ?? n.kind}
              </p>
              {#if n.signature}<p class="sig"><code>{n.signature}</code></p>{/if}
            {/each}
          </div>
        {/if}

        <h4>Components</h4>
        <ul class="refs">
          {#each step.focus as id (id)}
            <li>
              <button type="button" class="ref" aria-pressed={ws.selection === id} onclick={() => { ws.select(id); }} title="Open in Info">
                <span class="k">{nodes[id]?.kind ?? "node"}</span>
                <span class="l">{label(id)}</span>
                {#if nodes[id]?.file}<span class="f">{nodes[id]?.file}</span>{/if}
              </button>
            </li>
          {/each}
        </ul>
        {/if}

        {#if step.checkpoint}
          {#key step.id}
            <Checkpoint {tour} {step} checkpoint={step.checkpoint} {label} />
          {/key}
        {/if}
      </article>
    {/if}

    <footer class="nav">
      <button type="button" onclick={() => tour.prev()} disabled={tour.index === 0}>Previous</button>
      {#if tour.index < path.steps.length - 1}
        <button type="button" class="primary" onclick={() => tour.next()}>Next</button>
      {:else}
        <button type="button" class="primary" onclick={() => tour.close()}>Finish</button>
      {/if}
    </footer>
  </section>
{:else}
  <section class="list" aria-label="Tours">
    {#if tour.listError || !tour.list || tour.list.paths.length === 0}
      <div class="empty">
        <h2>{ws.persona === "learn" ? "Your tour will appear here" : "No tour yet"}</h2>
        {#if tour.listError}
          <p class="alert" role="status">{tour.listError}</p>
          <button type="button" onclick={() => tour.load()}>Try again</button>
        {:else if !tour.list}
          <p class="muted">Loading tours…</p>
        {:else}
          <p class="muted">Nothing to walk through yet for this repository. Click a card on the canvas to read it in the Info tab.</p>
          {#if ws.persona === "learn"}
            <p class="muted">Or <button type="button" class="link" onclick={() => ws.setTab("files")}>browse the files</button>.</p>
          {/if}
        {/if}
      </div>
    {:else}
      <h2>Tours</h2>
      <p class="muted">Pick a path. Each step moves the canvas to the code it is about.</p>
      {#if tour.error}<p class="alert" role="alert">{tour.error}</p>{/if}
      <ul class="paths">
        {#each tour.list.paths as p (p.id)}
          {@const read = p.steps.filter((s) => tour.progress[s.id] && tour.progress[s.id] !== "stale").length}
          {@const stale = p.steps.filter((s) => tour.progress[s.id] === "stale").length}
          {@const problems = p.problems ?? []}
          <li>
            {#if p.kind === "plan" && p.steps.length === 0}
              <div class="path idle">
                <span class="kind">{KIND.plan}</span>
                <span class="title">{p.title}</span>
                <span class="muted small">No steps{#if problems.length} · {problemsLabel(problems.length)}{/if}</span>
                {#each problems as pr, i (i)}<span class="small notice">{pr.message}</span>{/each}
              </div>
            {:else}
              <button type="button" class="path" onclick={() => tour.start(p.id)}>
                <span class="kind">{KIND[p.kind] ?? p.kind.replaceAll("_", " ")}</span>
                <span class="title">{p.title}</span>
                <span class="muted small">{plural(p.steps.length, "step")} · {minutes(p.steps)} min · {read} read{#if p.kind === "plan" && problems.length}{` · ${problemsLabel(problems.length)}`}{/if}</span>
                {#if stale}<span class="chip inferred">{stale} changed since read</span>{/if}
              </button>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </section>
{/if}

<style>
  .full { margin: 0; font-size: var(--text-sm); }
  h2 { font-size: var(--text-lg); margin: 0 0 var(--space-1); }
  h3 { font-size: var(--text-md); margin: 0 0 var(--space-2); }
  h4 { font-size: var(--text-xs); text-transform: uppercase; letter-spacing: 0.07em; color: var(--muted); margin: var(--space-4) 0 var(--space-1); }
  p { margin: 0 0 var(--space-2); }
  .small { font-size: var(--text-xs); }
  .empty { text-align: center; padding: var(--space-5) var(--space-3); }
  .paths { list-style: none; margin: var(--space-3) 0 0; padding: 0; display: grid; gap: var(--space-2); }
  .path { width: 100%; display: grid; gap: 0.2rem; text-align: left; padding: var(--space-3); background: var(--surface-2); border: 1px solid var(--border); border-radius: var(--radius); }
  button.path:hover:not(:disabled) { border-color: var(--accent-line); background: var(--accent-soft); }
  .path.idle { border-style: dashed; }
  .notice { color: var(--warn); overflow-wrap: anywhere; }
  .team { border: 1px solid var(--accent-line); background: var(--accent-soft); border-radius: var(--radius); padding: var(--space-2) var(--space-3); margin-bottom: var(--space-2); }
  .team h4 { margin-top: 0; }
  .team p { white-space: pre-line; overflow-wrap: anywhere; margin: 0; }
  .path .kind { font-size: var(--text-xs); text-transform: uppercase; letter-spacing: 0.07em; color: var(--accent); }
  .path .title { font-weight: 600; color: var(--text); }
  .back { padding-left: 0; color: var(--accent); }
  .meta { font-size: var(--text-sm); }
  .bar { display: flex; gap: 4px; margin: var(--space-2) 0 var(--space-4); }
  .seg { flex: 1; height: 6px; padding: 0; border-radius: 3px; border: 0; background: var(--border-strong); min-height: 0; }
  .seg.seen { background: var(--accent-line); }
  .seg.stale { background: var(--warn); }
  .seg.here { background: var(--accent); box-shadow: 0 0 0 2px var(--accent-soft); }
  .seg:focus-visible { box-shadow: var(--focus-ring); }
  .step { background: var(--surface-2); border: 1px solid var(--border); border-radius: var(--radius); padding: var(--space-4); }
  .count { font-family: var(--mono); font-size: var(--text-xs); color: var(--accent); margin-bottom: var(--space-1); }
  .text p { color: var(--text); line-height: 1.55; }
  .cite { font-size: var(--text-xs); color: var(--muted); margin-left: 0.25rem; }
  .stale-note { border: 1px solid var(--warn); background: var(--warn-soft); border-radius: var(--radius); padding: var(--space-2) var(--space-3); font-size: var(--text-sm); }
  .problem { border: 1px solid var(--warn); background: var(--warn-soft); border-radius: var(--radius); padding: var(--space-2) var(--space-3); font-size: var(--text-sm); overflow-wrap: anywhere; }
  .hop { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-2); font-size: var(--text-sm); color: var(--muted); }
  .hop.weak { color: var(--text); }
  .chip { font-family: var(--mono); font-size: 0.6875rem; padding: 0 0.4rem; border-radius: 4px; border: 1px solid var(--border-strong); color: var(--muted); white-space: nowrap; }
  .chip.inferred, .chip.weakest { color: var(--warn); border-color: var(--warn); }
  .chip.ambiguous { color: var(--danger); border-color: var(--danger); }
  .refs { list-style: none; margin: 0; padding: 0; display: grid; gap: 4px; }
  .ref { width: 100%; display: flex; align-items: baseline; gap: var(--space-2); text-align: left; padding: 0.35rem var(--space-2); background: var(--bg); border: 1px solid var(--border); border-radius: var(--radius); }
  .ref[aria-pressed="true"] { border-color: var(--accent-line); background: var(--accent-soft); }
  .ref .k { font-family: var(--mono); font-size: 0.6875rem; color: var(--accent); }
  .ref .l { font-family: var(--mono); font-size: var(--text-sm); color: var(--text); }
  .ref .f { margin-left: auto; font-size: var(--text-xs); color: var(--muted); overflow-wrap: anywhere; }
  .nav { display: flex; justify-content: space-between; gap: var(--space-2); margin-top: var(--space-4); position: sticky; bottom: calc(-1 * var(--space-6)); padding: var(--space-3) 0; background: var(--surface); }
  .primary { background: var(--accent); color: var(--accent-text); border-color: var(--accent); }
  .primary:hover:not(:disabled) { background: var(--accent-hover); border-color: var(--accent-hover); }
  .sig code { font-size: var(--text-xs); color: var(--muted); overflow-wrap: anywhere; white-space: pre-wrap; }
  .link { all: unset; color: var(--accent); cursor: pointer; text-decoration: underline; }
  .link:focus-visible { box-shadow: var(--focus-ring); border-radius: 2px; }
  .alert { color: var(--danger); background: var(--danger-soft); border-radius: var(--radius); padding: var(--space-2) var(--space-3); }
</style>
