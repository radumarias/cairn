<script lang="ts">
  import { tick } from "svelte";
  import { SHORTCUTS } from "./shortcuts";

  let { open = $bindable(false) }: { open: boolean } = $props();

  let dialog = $state<HTMLDivElement>();
  let opener: HTMLElement | null = null;

  $effect(() => {
    if (!open) return;
    opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    void tick().then(() => dialog?.focus());
    return () => opener?.focus();
  });

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" || e.key === "?") {
      e.preventDefault();
      open = false;
    }
  }
</script>

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={() => (open = false)}>
    <div
      class="sheet"
      role="dialog"
      aria-modal="true"
      aria-labelledby="shortcuts-title"
      tabindex="-1"
      bind:this={dialog}
      onkeydown={onKey}
      onclick={(e) => e.stopPropagation()}
    >
      <header>
        <h2 id="shortcuts-title">Keyboard shortcuts</h2>
        <button type="button" class="icon" aria-label="Close" onclick={() => (open = false)}>
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" /></svg>
        </button>
      </header>
      <div class="groups">
        {#each SHORTCUTS as g (g.title)}
          <section>
            <h3>{g.title}</h3>
            <dl>
              {#each g.items as s (s.description)}
                <div class="row">
                  <dt>
                    {#each s.keys as k, i (k)}{#if i > 0}<span class="or">or</span>{/if}<kbd>{k}</kbd>{/each}
                  </dt>
                  <dd>{s.description}</dd>
                </div>
              {/each}
            </dl>
          </section>
        {/each}
      </div>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 30;
    display: grid;
    place-items: center;
    background: var(--overlay);
    padding: var(--space-4);
  }
  .sheet {
    width: min(36rem, 100%);
    max-height: 85vh;
    overflow: auto;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow);
    padding: var(--space-5);
  }
  .sheet:focus-visible { outline: none; box-shadow: var(--shadow), var(--focus-ring); }
  header { display: flex; align-items: center; justify-content: space-between; margin-bottom: var(--space-3); }
  h2 { margin: 0; font-size: var(--text-xl); }
  h3 {
    margin: var(--space-4) 0 var(--space-2);
    font-size: var(--text-xs);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--muted);
    font-weight: 600;
  }
  dl { margin: 0; }
  .row {
    display: grid;
    grid-template-columns: 10rem 1fr;
    gap: var(--space-3);
    align-items: center;
    padding: var(--space-2) 0;
    border-top: 1px solid var(--border);
  }
  dt { display: flex; gap: var(--space-1); align-items: center; flex-wrap: wrap; }
  dd { margin: 0; color: var(--text); font-size: var(--text-md); }
  .or { color: var(--muted); font-size: var(--text-xs); padding: 0 0.15rem; }
</style>
