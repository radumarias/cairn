<script lang="ts" module>
  export const WELCOME_KEY = "cairn.welcome";

  /** Whether the welcome was already closed on this machine. */
  export function welcomeSeen(storage: Pick<Storage, "getItem"> | null = safeStorage()): boolean {
    try {
      return storage?.getItem(WELCOME_KEY) === "seen";
    } catch {
      return false;
    }
  }

  function safeStorage(): Storage | null {
    try {
      return window.localStorage;
    } catch {
      return null;
    }
  }
</script>

<script lang="ts">
  import { tick } from "svelte";

  let { open = $bindable(false) }: { open: boolean } = $props();

  let first = $state<HTMLButtonElement>();
  let opener: HTMLElement | null = null;

  $effect(() => {
    if (!open) return;
    opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    void tick().then(() => first?.focus());
    return () => opener?.focus();
  });

  // However it closes (the button, Esc, the shell), it stays closed for good. Not on unmount:
  // a welcome nobody closed shows again.
  let shown = false;
  $effect(() => {
    if (open) shown = true;
    else if (shown) {
      shown = false;
      remember();
    }
  });

  function remember() {
    try {
      safeStorage()?.setItem(WELCOME_KEY, "seen");
    } catch {
      // Not kept: the welcome shows again next time, which is harmless.
    }
  }

  function close() {
    open = false;
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      close();
    }
  }

  const cards = [
    {
      title: "Learn",
      text: "Chapters of short stops, each beside a drawing, the map or the code. Every stop names the lines it rests on, and a question shows what stayed.",
      icon: "M12 3v4M8 7h8v4H8zM6 11h12v4H6zM4 15h16v5H4z",
    },
    {
      title: "Explore",
      text: "Every file on one map, sorted into layers. Filter by what is in this codebase, open a file, and see what it uses and what would notice a change.",
      icon: "M4 6l5-2 6 2 5-2v14l-5 2-6-2-5 2zM9 4v14M15 6v14",
    },
    {
      title: "Flows",
      text: "One request at a time, step by step: who calls whom, what is passed on, and which other ways it can go.",
      icon: "M5 4v16M12 4v16M19 4v16M5 8h7M12 12h7M12 16H5",
    },
    {
      title: "Find anything",
      text: "Press / or Ctrl+K and type part of a name. ? lists every shortcut, and the older screens are under More.",
      icon: "M10.5 4a6.5 6.5 0 1 1 0 13 6.5 6.5 0 0 1 0-13zM15.5 15.5L20 20",
    },
  ];
</script>

{#if open}
  <div class="backdrop">
    <div class="sheet" role="dialog" aria-modal="true" aria-labelledby="welcome-title" tabindex="-1" onkeydown={onKey}>
      <header>
        <p class="eyebrow">Welcome</p>
        <h2 id="welcome-title">Learn this codebase one step at a time</h2>
        <p class="muted lead">Cairn turns graphify's graph of the repository into chapters, a map and flows. It all runs on this machine.</p>
      </header>
      <ol class="cards">
        {#each cards as c, i (c.title)}
          <li class="card">
            <span class="num" aria-hidden="true">{i + 1}</span>
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d={c.icon} /></svg>
            <h3>{c.title}</h3>
            <p>{c.text}</p>
          </li>
        {/each}
      </ol>
      <footer>
        <button type="button" class="primary" bind:this={first} onclick={close}>Start exploring</button>
      </footer>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 40;
    display: grid;
    place-items: center;
    padding: var(--space-4);
    background: var(--overlay);
  }
  .sheet {
    width: min(52rem, 100%);
    max-height: 90vh;
    overflow: auto;
    padding: var(--space-6);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow);
  }
  .sheet:focus-visible { outline: none; }
  .eyebrow {
    margin: 0 0 var(--space-2);
    font-size: var(--text-xs);
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--accent);
  }
  h2 { font-size: 1.5rem; margin: 0 0 var(--space-2); }
  .lead { margin: 0 0 var(--space-5); max-width: 40rem; }
  .cards {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-3);
  }
  .card {
    position: relative;
    padding: var(--space-4);
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .card svg { width: 1.5rem; height: 1.5rem; fill: none; stroke: var(--accent); stroke-width: 1.5; stroke-linecap: round; stroke-linejoin: round; }
  .num { position: absolute; top: var(--space-3); right: var(--space-4); color: var(--faint); font-size: var(--text-xs); font-variant-numeric: tabular-nums; }
  h3 { margin: var(--space-2) 0 var(--space-1); font-size: var(--text-lg); }
  .card p { margin: 0; color: var(--muted); font-size: var(--text-md); }
  footer { display: flex; justify-content: flex-end; margin-top: var(--space-5); }
  footer button { padding: 0.45rem 1.1rem; }
  @media (max-width: 640px) { .cards { grid-template-columns: 1fr; } }
</style>
