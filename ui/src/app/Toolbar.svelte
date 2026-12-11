<script lang="ts">
  import DiffToggle from "../features/diff/DiffToggle.svelte";
  import { setTheme, theme, type ThemePreference } from "../lib/theme";
  import ExportMenu from "../features/export/ExportMenu.svelte";
  import ProgressToggle from "../features/progress/ProgressToggle.svelte";
  import FilterMenu from "../features/filters/panel/FilterMenu.svelte";
  import { useWorkspace, viewHash, type CanvasView } from "../lib/workspace";

  interface Props {
    views: CanvasView[];
    active: string;
    selection: string | null;
    repoName: string | null;
    onsearch: () => void;
    onhelp: () => void;
    onwelcome: () => void;
  }
  let { views, active, selection, repoName, onsearch, onhelp, onwelcome }: Props = $props();

  const ws = useWorkspace();
  const primary = $derived(views.filter((v) => v.primary));
  const more = $derived(views.filter((v) => !v.primary));
  const activeInMore = $derived(more.find((v) => v.id === active));
  const hrefOf = (v: CanvasView) => v.href?.(selection) ?? viewHash(v.id);

  const mac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform ?? "");

  const themes: { id: ThemePreference; label: string }[] = [
    { id: "dark", label: "Dark theme" },
    { id: "light", label: "Light theme" },
    { id: "system", label: "Follow the system theme" },
  ];

  let menu = $state<HTMLDetailsElement>();
  function closeMenu() {
    if (menu) menu.open = false;
  }
  function onMenuKey(e: KeyboardEvent) {
    if (e.key === "Escape" && menu?.open) {
      e.preventDefault();
      closeMenu();
      menu.querySelector("summary")?.focus();
    }
  }
</script>

<svelte:window onclick={(e) => menu?.open && !menu.contains(e.target as Node) && closeMenu()} />

<header class="toolbar">
  <a class="brand" href="#/start" aria-label="Cairn home">
    <svg viewBox="0 0 24 24" aria-hidden="true" class="mark">
      <ellipse cx="12" cy="19.2" rx="8.6" ry="2.9" class="s1" />
      <ellipse cx="12" cy="13.6" rx="6.2" ry="2.5" class="s2" />
      <ellipse cx="12.4" cy="8.6" rx="4.1" ry="2.1" class="s3" />
      <ellipse cx="11.8" cy="4.6" rx="2.2" ry="1.4" class="s4" />
    </svg>
    <span class="word">Cairn</span>
  </a>
  {#if repoName}
    <span class="repo" title="Repository">{repoName}</span>
  {/if}

  <nav aria-label="Views" class="views">
    {#each primary as v (v.id)}
      <a href={hrefOf(v)} aria-current={v.id === active ? "page" : undefined}>{v.label}</a>
    {/each}
    {#if more.length}
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <details class="more" bind:this={menu} onkeydown={onMenuKey}>
        <summary aria-current={activeInMore ? "page" : undefined}>
          {activeInMore ? activeInMore.label : "More"}
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 6l4 4 4-4" /></svg>
        </summary>
        <ul>
          {#each more as v (v.id)}
            <li>
              <a href={hrefOf(v)} aria-current={v.id === active ? "page" : undefined} onclick={closeMenu}>{v.label}</a>
            </li>
          {/each}
        </ul>
      </details>
    {/if}
  </nav>

  <button type="button" class="search" onclick={onsearch} aria-keyshortcuts="/ Control+K Meta+K">
    <svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="7" cy="7" r="4.5" /><path d="M10.5 10.5L14 14" /></svg>
    <span class="hint">Search symbols and files</span>
    <span class="keys" aria-hidden="true"><kbd>/</kbd><kbd>{mac ? "⌘" : "Ctrl"} K</kbd></span>
  </button>

  <div class="end">
    <div class="tools" role="group" aria-label="Canvas tools">
      <FilterMenu />
      <ExportMenu />
      {#if active === "explore"}
        <button
          type="button"
          class="tool"
          aria-pressed={ws.tool === "path"}
          title="Pick two things and draw the route between them"
          onclick={() => ws.setTool(ws.tool === "path" ? "select" : "path")}
        >
          <svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="3.5" cy="12" r="1.7" /><circle cx="12.5" cy="4" r="1.7" /><path d="M5 11c4 0 2-6 6-6" /></svg>
          <span class="lbl">Path</span>
        </button>
        <ProgressToggle />
      {/if}
    </div>
    <DiffToggle />
    <div class="theme" role="group" aria-label="Theme">
      {#each themes as t (t.id)}
        <button
          type="button"
          class="icon"
          aria-label={t.label}
          title={t.label}
          aria-pressed={theme.preference === t.id}
          onclick={() => setTheme(t.id)}
        >
          {#if t.id === "dark"}
            <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M13 9.6A5.5 5.5 0 1 1 6.4 3a4.4 4.4 0 0 0 6.6 6.6z" /></svg>
          {:else if t.id === "light"}
            <svg viewBox="0 0 16 16" aria-hidden="true">
              <circle cx="8" cy="8" r="2.8" />
              <path d="M8 1.5v1.6M8 12.9v1.6M1.5 8h1.6M12.9 8h1.6M3.4 3.4l1.1 1.1M11.5 11.5l1.1 1.1M3.4 12.6l1.1-1.1M11.5 4.5l1.1-1.1" />
            </svg>
          {:else}
            <svg viewBox="0 0 16 16" aria-hidden="true"><rect x="2" y="3" width="12" height="8.5" rx="1.5" /><path d="M6 14h4M8 11.5V14" /></svg>
          {/if}
        </button>
      {/each}
    </div>
    <button type="button" class="icon" aria-label="Show the welcome" title="Welcome" onclick={onwelcome}>
      <svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="6" /><path d="M8 7.2v3.6M8 5.1v.1" /></svg>
    </button>
    <button type="button" class="icon" aria-label="Keyboard shortcuts" title="Keyboard shortcuts (?)" aria-keyshortcuts="?" onclick={onhelp}>
      <svg viewBox="0 0 16 16" aria-hidden="true"><rect x="1.5" y="4" width="13" height="8.5" rx="1.5" /><path d="M4 7h.1M6.5 7h.1M9 7h.1M11.5 7h.1M5 9.8h6" /></svg>
    </button>
  </div>
</header>

<style>
  .toolbar {
    /* A size container is also a stacking context: lift it so its menus open over the canvas. */
    container: toolbar / inline-size;
    position: relative;
    z-index: 30;
    height: var(--toolbar-h);
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: 0 var(--space-4);
    background: var(--surface);
    border-bottom: 1px solid var(--border);
  }
  .brand {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--text);
    text-decoration: none;
    font-weight: 650;
    font-size: 1rem;
    letter-spacing: -0.01em;
    padding: 0.2rem 0.25rem;
  }
  .mark { width: 1.5rem; height: 1.5rem; }
  .mark .s1 { fill: var(--faint); }
  .mark .s2 { fill: var(--muted); }
  .mark .s3 { fill: var(--text); opacity: 0.85; }
  .mark .s4 { fill: var(--accent); }
  .repo {
    font-family: var(--mono);
    font-size: var(--text-sm);
    color: var(--muted);
    padding: 0.15rem 0.55rem;
    border: 1px solid var(--border);
    border-radius: 999px;
    max-width: 14rem;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .views {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 3px;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .views a, .views summary {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: 0.25rem 0.75rem;
    border-radius: var(--radius-sm);
    color: var(--muted);
    text-decoration: none;
    font-size: var(--text-md);
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
  }
  .views a:hover, .views summary:hover { color: var(--text); background: var(--surface-2); text-decoration: none; }
  .views a[aria-current="page"], .views summary[aria-current="page"] {
    color: var(--text);
    background: var(--surface-3);
    box-shadow: inset 0 -2px 0 var(--accent);
  }
  .more { position: relative; }
  .more summary { list-style: none; }
  .more summary::-webkit-details-marker { display: none; }
  .more summary svg { width: 0.8rem; height: 0.8rem; fill: none; stroke: currentColor; stroke-width: 1.6; }
  .more ul {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    z-index: 20;
    min-width: 11rem;
    margin: 0;
    padding: var(--space-1);
    list-style: none;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    box-shadow: var(--shadow);
  }
  .more ul a { display: flex; width: 100%; padding: 0.4rem 0.6rem; }

  .search {
    flex: 1;
    max-width: 36rem;
    min-width: 7rem;
    height: 2.1rem;
    margin-left: auto;
    justify-content: flex-start;
    background: var(--bg);
    border-color: var(--border);
    color: var(--faint);
    cursor: text;
  }
  .search:hover:not(:disabled) { background: var(--bg); border-color: var(--border-strong); color: var(--muted); }
  .search svg { width: 0.95rem; height: 0.95rem; fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; flex: none; }
  .hint { flex: 1; text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .keys { display: inline-flex; gap: var(--space-1); }

  .end { display: flex; align-items: center; gap: var(--space-2); margin-left: auto; }
  .tools { display: flex; align-items: center; gap: var(--space-2); margin-right: var(--space-1); }
  /* Global inside the group: a feature's own switch (ProgressToggle) is styled the same. */
  .tools :global(.tool) {
    height: 2.1rem;
    padding: 0 0.7rem;
    background: var(--bg);
    border-color: var(--border);
    color: var(--muted);
    font-weight: 500;
  }
  .tools :global(.tool svg) { width: 0.95rem; height: 0.95rem; fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; }
  .tools :global(.tool:hover:not(:disabled)) { color: var(--text); background: var(--surface-2); }
  .tools :global(.tool[aria-pressed="true"]) { background: var(--accent-soft); border-color: var(--accent-line); color: var(--accent); }
  .theme {
    display: flex;
    gap: 2px;
    padding: 2px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg);
  }
  .theme button.icon { width: 1.75rem; height: 1.75rem; border-radius: var(--radius-sm); }
  .theme button[aria-pressed="true"] { background: var(--surface-3); color: var(--accent); }

  @media (max-width: 1500px) {
    .keys { display: none; }
  }
  /* The toolbar holds views, search, tools, the diff toggle and theme on one row. When the
     row is short of room, the canvas tools show as icons: each label is hidden
     visually but stays the button's accessible name, and the title is the tooltip. */
  @container toolbar (max-width: 1360px) {
    .tools :global(.lbl) {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
    .repo { max-width: 9rem; }
  }
  @media (max-width: 1100px) {
    .repo { display: none; }
  }
</style>
