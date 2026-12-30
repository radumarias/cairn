<script lang="ts">
  import { CodeView } from "../../lib/code-view";
  import { Splitter, sizes } from "../../lib/split";
  import { focusCanvas } from "../canvas/hooks.svelte";
  import { viewKeyBlocked } from "../shortcuts/shortcuts";
  import CheckpointCard from "./CheckpointCard.svelte";
  import LessonSlot from "./LessonSlot.svelte";
  import { minutesLabel, noteOnly, planWide, stepProblems, type Player } from "./playerState.svelte";
  import { pathHref } from "./url";

  let { player }: { player: Player } = $props();
  const path = $derived(player.path);
  const step = $derived(player.step);
  const last = $derived(!!path && player.index === path.steps.length - 1);
  const wide = $derived(path ? planWide(path) : []);
  const notes = $derived(path && step ? stepProblems(path, step.id) : []);
  const bare = $derived(!!step && noteOnly(step));
  const finished = $derived(!!path && player.done === path.steps.length);

  /** A citation of the lesson that the code view below moved to, for the step it was opened in. */
  let cited = $state<{ step: string; line: number } | null>(null);
  $effect(() => {
    void step?.id;
    cited = null;
  });
  const at = $derived(step ? player.place(step) : null);
  const mark = $derived(cited && step && cited.step === step.id ? { start: cited.line, end: cited.line } : at ? { start: at.start, end: at.end } : null);
  /** A citation in the lesson moves this step's code view to its line when the line is in view, rather than opening a second one. */
  function onCite(c: { file: string; line: number }): boolean {
    const s = player.source;
    if (!step || !s || s.file !== c.file || c.line < s.span.start || c.line > s.span.end) return false;
    cited = { step: step.id, line: c.line };
    return true;
  }

  /** The list mark: a step that was stale on opening keeps "!" until it is answered, though opening it records it read. */
  function markOf(id: string): string {
    const st = player.progress[id];
    if (st === "passed") return "✓";
    if (st === "failed") return "✗";
    if (player.stale[id]) return "!";
    return st === "read" ? "•" : "";
  }

  /** Open the card canvas with this step's nodes in focus, as the side-panel Tour does. */
  function showOnCanvas() {
    if (!step?.focus.length) return;
    focusCanvas(step.focus);
    location.hash = "#/explore";
  }

  // The keys are listed in the shortcuts overlay (features/shortcuts), which also decides when they are off.
  function onKey(e: KeyboardEvent) {
    if (!location.hash.startsWith("#/paths") || !path) return;
    if (viewKeyBlocked(e)) return;
    const inCode = e.target instanceof Element && !!e.target.closest(".cm-editor");
    let handled = true;
    if (/^[1-9]$/.test(e.key) && player.checkpoint) player.choose(Number(e.key) - 1);
    else if ((e.key === "ArrowRight" && !inCode) || e.key === "n" || e.key === "j") void player.next();
    else if ((e.key === "ArrowLeft" && !inCode) || e.key === "p" || e.key === "k") void player.prev();
    else if (e.key === "Enter" && player.checkpoint && !player.result && player.chosen.length && !(e.target instanceof HTMLAnchorElement) && !(e.target instanceof HTMLButtonElement && !e.target.closest(".check"))) void player.submit();
    else if (e.key === "r" && player.result && !player.result.correct) player.retry();
    else handled = false;
    if (handled) e.preventDefault();
  }
</script>

<svelte:window onkeydown={onKey} />

{#if player.error && !path}
  <section class="msg"><p class="error" role="alert">Could not open the path: {player.error}</p><p><a href="#/paths">Back to the paths</a></p></section>
{:else if !path || !step}
  <section class="msg"><p class="muted" role="status">Loading the path.</p></section>
{:else}
  <div class="player" data-testid="player" style:--outline-w="{sizes.playerOutline.value}px" style:--facts-w="{sizes.playerFacts.value}px">
    <nav class="steps" aria-label="Steps of {path.title}">
      <p class="back"><a href="#/paths">All paths</a></p>
      <h2>{path.title}</h2>
      {#each wide as pr, i (i)}<p class="notice" role="note" data-testid="plan-problem">{pr.message}</p>{/each}
      <ol>
        {#each path.steps as s, i (s.id)}
          <li>
            <a href={pathHref(path.id, i)} aria-current={i === player.index ? "step" : undefined} class:cur={i === player.index}>
              <span class="mark" aria-hidden="true">{markOf(s.id)}</span>
              <span>{noteOnly(s) ? "" : `${i + 1}. `}{s.title}</span>
              <span class="sr">{player.stale[s.id] ? "changed since you last read it" : (player.progress[s.id] ?? "not read")}</span>
            </a>
          </li>
        {/each}
      </ol>
    </nav>
    <Splitter size={sizes.playerOutline} label="Resize the steps list" grows="right" />

    <section class="lesson" aria-labelledby="step-h">
      <h3 id="step-h">{step.title}</h3>
      {#if player.error}<p class="error" role="alert">{player.error}</p>{/if}
      {#if player.stale[step.id]}
        <p class="notice" role="status" data-testid="stale-note"><strong>Changed since you last read this.</strong> The code behind this step was edited, so the lesson may be out of date.</p>
      {/if}
      {#each notes as pr, i (i)}<p class="notice" role="note" data-testid="step-problem">{pr.message}</p>{/each}
      {#if step.note}
        <section class="note" aria-label="From your team">
          <h4>From your team</h4>
          <p>{step.note}</p>
        </section>
      {/if}
      <!-- Keyed by step: two steps about one node share a narration, but an open citation belongs to one step. -->
      {#if !bare}{#key step.id}<LessonSlot pathId={path.id} {step} nodes={player.nodes} oncite={onCite} onclose={() => (cited = null)} />{/key}{/if}
      {#if player.source}
        <div class="code">
          <CodeView
            text={player.source.text}
            file={player.source.file}
            firstLine={player.source.span.start}
            highlight={mark}
          />
        </div>
      {:else if player.sourceError}
        <p class="error" role="alert">Could not load the code: {player.sourceError}</p>
      {/if}
      {#if player.checkpoint}<CheckpointCard {player} cp={player.checkpoint} />{/if}
      <div class="nav">
        {#if step.focus.length}<button type="button" onclick={showOnCanvas}>Show on canvas</button>{/if}
        <button type="button" onclick={() => player.prev()} disabled={player.index === 0}><kbd>p</kbd> Previous</button>
        <button type="button" class="primary" onclick={() => player.next()} disabled={last}>Next <kbd>n</kbd></button>
      </div>
      {#if last && finished}
        <p class="done" role="status">You reached the end of this path. <a href="#/paths">Pick another path</a></p>
      {/if}
    </section>

    <Splitter size={sizes.playerFacts} label="Resize the position and facts" />
    <aside class="facts" aria-label="Position and facts">
      <h3>Position</h3>
      <p data-testid="position">Step {player.index + 1} of {path.steps.length}</p>
      <p class="muted">{minutesLabel(step.minutes)} here, {minutesLabel(player.minutesLeft)} left. {player.done} of {path.steps.length} read.</p>
      {#if !bare}<h3>In the graph</h3>{/if}
      {#each step.focus as id (id)}
        {@const n = player.nodes[id]}
        <dl>
          <dt><a href="#/node?id={encodeURIComponent(id)}">{n?.label ?? id}</a></dt>
          {#if n}
            <dd>{n.kind}{n.complexity ? `, ${n.complexity}` : ""}</dd>
            {#if n.file}<dd class="at">{n.file}{n.span ? `:${n.span.start}` : ""}</dd>{/if}
          {/if}
        </dl>
      {/each}
      <p class="keys muted">Keys: <kbd>n</kbd> / <kbd>p</kbd> or arrows move; <kbd>1</kbd>-<kbd>9</kbd> choose; <kbd>Enter</kbd> checks; <kbd>?</kbd> lists all keys.</p>
    </aside>
  </div>
{/if}

<style>
  .msg { padding: var(--space-4); }
  .player {
    display: grid;
    grid-template-columns: min(var(--outline-w), 30%) auto minmax(0, 1fr) auto min(var(--facts-w), 30%);
    column-gap: var(--space-2);
    row-gap: var(--space-4);
    padding: var(--space-4);
    align-items: start;
  }
  @media (max-width: 60rem) {
    .player { grid-template-columns: 1fr; }
    .player > :global(.splitter) { display: none; }
  }
  h2 { font-size: var(--text-base); margin: 0 0 var(--space-2); }
  h3 { font-size: var(--text-sm); margin: 0 0 var(--space-2); }
  .facts h3 { font-size: var(--text-xs); text-transform: uppercase; letter-spacing: 0.07em; color: var(--muted); margin-top: var(--space-3); }
  .back { margin: 0 0 var(--space-2); font-size: var(--text-sm); }
  ol { list-style: none; margin: 0; padding: 0; display: grid; gap: 2px; }
  ol a { display: flex; gap: var(--space-2); padding: 0.3rem var(--space-2); border-radius: var(--radius); color: inherit; text-decoration: none; font-size: var(--text-sm); }
  ol a:hover { background: var(--accent-soft); }
  ol a.cur { background: var(--accent-soft); border: 1px solid var(--accent-line); font-weight: 600; }
  a:focus-visible, button:focus-visible { outline: none; box-shadow: var(--focus-ring); }
  .mark { width: 1ch; color: var(--accent); }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .lesson { display: grid; gap: var(--space-3); min-width: 0; }
  .code { border: 1px solid var(--border); border-radius: var(--radius); overflow: hidden; }
  .nav { display: flex; justify-content: space-between; gap: var(--space-2); }
  .primary { background: var(--accent); color: var(--accent-text); border-color: var(--accent); }
  button:disabled { opacity: 0.5; }
  kbd { font-family: var(--mono); font-size: var(--text-xs); border: 1px solid var(--border-strong); border-radius: 4px; padding: 0 0.35rem; }
  dl { margin: 0 0 var(--space-2); }
  dt { font-family: var(--mono); font-size: var(--text-sm); }
  dd { margin: 0; color: var(--muted); font-size: var(--text-xs); }
  .at { font-family: var(--mono); }
  .notice { margin: 0 0 var(--space-2); padding: var(--space-2); border: 1px solid var(--warn); background: var(--warn-soft); border-radius: var(--radius); font-size: var(--text-sm); overflow-wrap: anywhere; }
  .note { padding: var(--space-3); border: 1px solid var(--accent-line); background: var(--accent-soft); border-radius: var(--radius); }
  .note h4 { margin: 0 0 var(--space-1); font-size: var(--text-xs); text-transform: uppercase; letter-spacing: 0.07em; color: var(--muted); }
  .note p { white-space: pre-line; overflow-wrap: anywhere; }
  .keys { font-size: var(--text-xs); margin-top: var(--space-3); }
  .error { color: var(--danger); }
  .done { color: var(--accent); }
  p { margin: 0 0 var(--space-1); }
</style>
