<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import { useWorkspace } from "../../lib/workspace";
  import { diffMode } from "./diff.svelte";

  const ws = useWorkspace();
  const diff = $derived(diffMode.overlay);
  const byId = $derived(new Map((diff?.nodes ?? []).map((n) => [n.id, n] as const)));
  const label = (id: string) => byId.get(id);
  // A test that changed is also one to run.
  const tests = $derived([...(diff?.changed ?? []), ...(diff?.affected ?? [])].filter((id) => byId.get(id)?.kind === "test"));
  const testSet = $derived(new SvelteSet(tests));
</script>

{#if diffMode.on}
  <section class="diff" aria-label="Diff">
    <h2>
      Diff
      {#if diff?.base}<code title="Compared with {diff.base}">{diff.base.slice(0, 8)}</code>{/if}
    </h2>
    {#if diffMode.repos.length}
      <label class="pick">
        Repository
        <select value={diffMode.repo ?? ""} onchange={(e) => diffMode.choose(e.currentTarget.value || null)}>
          <option value="">Choose a repository</option>
          {#each diffMode.repos as name (name)}<option value={name}>{name}</option>{/each}
        </select>
      </label>
    {/if}
    {#if diffMode.error}
      <p class="note" role="alert">{diffMode.error}</p>
    {:else if diffMode.loading && !diff}
      <p class="note">Reading the diff…</p>
    {:else if diffMode.repos.length && diffMode.repo === null}
      <p class="note">Each repository has its own history. Choose the one to compare; nothing is marked until then.</p>
    {:else if diff?.status === "git_required"}
      <p class="note">Diff mode needs a git repository with at least one commit. Nothing is marked.</p>
    {:else if diff}
      {#snippet list(title: string, ids: readonly string[], tone: string)}
        <h3>{title} <span class="count">{ids.length}</span></h3>
        {#if ids.length}
          <ul class={tone}>
            {#each ids as id (id)}
              {@const n = label(id)}
              <li>
                <button type="button" class="ghost" onclick={() => ws.select(id)} title={n?.file ?? undefined}>
                  <span class="k">{n?.kind ?? "node"}</span>
                  <span class="l">{n?.label ?? id}</span>
                  {#if n?.file}<span class="f">{n.file}</span>{/if}
                </button>
              </li>
            {/each}
          </ul>
        {:else}
          <p class="note">None.</p>
        {/if}
      {/snippet}
      {@render list("Changed", diff.changed, "changed")}
      {@render list("Affected", diff.affected.filter((id) => !testSet.has(id)), "affected")}
      {@render list("Tests to run", tests, "affected")}
    {/if}
  </section>
{/if}

<style>
  .diff { flex: none; max-height: 45%; overflow: auto; padding: var(--space-3) var(--space-4); border-bottom: 1px solid var(--border); background: var(--surface-2); }
  h2 { font-size: var(--text-md); display: flex; align-items: baseline; gap: var(--space-2); margin: 0 0 var(--space-2); }
  h2 code { font-size: var(--text-xs); color: var(--muted); }
  h3 { font-size: var(--text-xs); text-transform: uppercase; letter-spacing: 0.07em; color: var(--muted); margin: var(--space-3) 0 var(--space-1); }
  .count { font-family: var(--mono); }
  .pick { display: flex; align-items: center; gap: var(--space-2); font-size: var(--text-sm); color: var(--muted); margin-bottom: var(--space-2); }
  .note { color: var(--muted); font-size: var(--text-sm); margin: 0; }
  ul { list-style: none; margin: 0; padding: 0; }
  li button { display: flex; align-items: baseline; gap: var(--space-2); width: 100%; text-align: left; padding: 0.2rem 0.4rem; font-size: var(--text-sm); }
  .changed .k { color: var(--danger); }
  .affected .k { color: var(--warn); }
  .k { font-family: var(--mono); font-size: var(--text-xs); }
  .l { font-family: var(--mono); overflow-wrap: anywhere; }
  .f { margin-left: auto; color: var(--faint); font-size: var(--text-xs); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 45%; }
</style>
