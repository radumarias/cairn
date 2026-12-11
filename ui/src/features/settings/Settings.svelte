<script lang="ts">
  import { get, post, type Schemas } from "../../api/client";
  import { READER_LEVELS, readerLevel, type ReaderLevel } from "../../lib/narration";

  let list = $state<Schemas["AgentList"] | null>(null);
  let error = $state<string | null>(null);
  let saving = $state(false);
  /** Bumped when a save fails, to redraw the radios from what the server holds. */
  let rev = $state(0);

  $effect(() => {
    const ctl = new AbortController();
    get("/api/agents", undefined, { signal: ctl.signal }).then(
      (l) => (list = l),
      (e) => {
        if (!ctl.signal.aborted) error = e instanceof Error ? e.message : "could not check for agents";
      },
    );
    return () => ctl.abort();
  });

  async function choose(id: string | null) {
    saving = true;
    error = null;
    try {
      // The body names a provider and nothing else.
      list = await post("/api/agents/select", { id });
    } catch (e) {
      error = e instanceof Error ? e.message : "could not save the choice";
      rev++;
    } finally {
      saving = false;
    }
  }

  const ready = (a: Schemas["Agent"]) => a.installed && a.signed_in;
  const anyReady = $derived(list?.agents.some(ready) ?? false);
</script>

<section class="settings" aria-label="Settings">
  <h2>Settings</h2>

  <h3>Local agent</h3>
  <p class="muted">Cairn uses the sign-in you already set up in your agent's own command line tool.</p>
  {#if error}<p role="alert" class="error">{error}</p>{/if}
  {#if !list && !error}<p class="muted" role="status">Looking for agents...</p>{/if}
  {#if list}
    {#if !anyReady}
      <p class="muted" role="status">No agent is ready. Everything else works; explanations show the code's own words.</p>
    {/if}
    {#key rev}
    <ul class="agents">
      {#each list.agents as a (a.id)}
        <li>
          <label>
            <input type="radio" name="agent" value={a.id} checked={list.selected === a.id}
              disabled={!ready(a) || saving} onchange={() => choose(a.id)} />
            <strong>{a.id}</strong>
          </label>
          {#if !a.installed}
            <span class="muted">not installed</span>
          {:else if a.signed_in}
            <span>signed in</span>{#if a.version}<span class="muted"> (version {a.version})</span>{/if}
          {:else}
            <span class="warn">not signed in</span>
            {#if a.sign_in_command}<span>: run <code>{a.sign_in_command}</code> in a terminal, then reload.</span>{/if}
          {/if}
        </li>
      {/each}
    </ul>
    {/key}
    {#if list.selected !== null}
      <button type="button" disabled={saving} onclick={() => choose(null)}>Use the first ready agent</button>
    {/if}
  {/if}

  <h3>Reader level</h3>
  <p class="muted">Who the explanations are written for.</p>
  <div role="radiogroup" aria-label="Reader level" class="levels">
    {#each READER_LEVELS as l (l)}
      <label>
        <input type="radio" name="level" value={l} checked={readerLevel.value === l}
          onchange={() => readerLevel.set(l as ReaderLevel)} /> {l}
      </label>
    {/each}
  </div>
</section>

<style>
  .agents { list-style: none; padding: 0; margin: 0 0 var(--space-2, 8px); }
  .agents li { padding: 4px 0; }
  .muted { color: var(--muted, inherit); }
  .warn { color: var(--warn, inherit); }
  .error { color: var(--danger, inherit); }
  .levels { display: flex; gap: var(--space-3, 12px); }
</style>
