<script lang="ts">
  import "../lib/atlas/styles";
  import DiffToggle from "../features/diff/DiffToggle.svelte";
  import ExportMenu from "../features/export/ExportMenu.svelte";
  import ProgressToggle from "../features/progress/ProgressToggle.svelte";
  import FilterMenu from "../features/filters/panel/FilterMenu.svelte";
  import Icon from "../lib/atlas/ui/Icon.svelte";
  import Logo from "../lib/atlas/ui/Logo.svelte";
  import Popover from "../lib/atlas/ui/Popover.svelte";
  import type { IconName } from "../lib/atlas/ui/icons";
  import { setTheme, theme, type ThemePreference } from "../lib/theme";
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
  const now = $derived(views.find((v) => v.id === active));
  const hrefOf = (v: CanvasView) => v.href?.(selection, v.id === active) ?? viewHash(v.id);

  const THEMES: { id: ThemePreference; label: string; icon: IconName }[] = [
    { id: "dark", label: "Dark", icon: "moon" },
    { id: "light", label: "Light", icon: "sun" },
    { id: "system", label: "Like the system", icon: "auto" },
  ];

  let open = $state<"more" | "theme" | null>(null);
  const toggle = (menu: "more" | "theme") => (open = open === menu ? null : menu);
  const close = () => (open = null);
</script>

<header class="toolbar" class:tooled={now && !now.wide}>
  <!-- What the bar has in every view looks like the Learn, Explore and Flows views. The tools of the older ones keep their own look. -->
  <div class="lx">
    <a class="brand" href="#/learn" aria-label="Cairn home"><Logo /><span>Cairn</span></a>
    {#if repoName}<span class="repo mono" title="Repository">{repoName}</span>{/if}
    <nav class="views" aria-label="Views">
      {#each primary as v (v.id)}
        <a href={hrefOf(v)} class:on={v.id === active} aria-current={v.id === active ? "page" : undefined}>{v.label}</a>
      {/each}
      <div class="anchor">
        <button type="button" class="tab" class:on={now && !now.primary} aria-label={now && !now.primary ? `${now.label}, more views` : "More views"} aria-haspopup="true" aria-expanded={open === "more"} onclick={() => toggle("more")}
          >{now && !now.primary ? now.label : "More"}<Icon n="down" s={13} /></button
        >
        <Popover open={open === "more"} onclose={close} class="menu" label="More views">
          <p>The screens Cairn had before Learn. They all still work.</p>
          {#each more as v (v.id)}
            <a href={hrefOf(v)} class:on={v.id === active} aria-current={v.id === active ? "page" : undefined} onclick={close}>{v.label}</a>
          {/each}
        </Popover>
      </div>
    </nav>
    <span class="grow"></span>
  </div>

  {#if now && !now.wide}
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
      <DiffToggle />
    </div>
  {/if}

  <div class="lx">
    <button type="button" class="searchbtn" onclick={onsearch} aria-label="Search" aria-keyshortcuts="/ Control+K Meta+K"><Icon n="search" /><span>Search</span><kbd>/</kbd></button>
    <button type="button" class="ghost sq" aria-label="Show the welcome" title="Welcome" onclick={onwelcome}><Icon n="info" /></button>
    <div class="anchor">
      <button type="button" class="ghost sq" aria-label="Theme" aria-haspopup="true" aria-expanded={open === "theme"} onclick={() => toggle("theme")}><Icon n={THEMES.find((t) => t.id === theme.preference)!.icon} /></button>
      <Popover open={open === "theme"} onclose={close} class="menu" label="Theme">
        {#each THEMES as t (t.id)}
          <button
            type="button"
            class:on={theme.preference === t.id}
            aria-pressed={theme.preference === t.id}
            onclick={() => {
              setTheme(t.id);
              close();
            }}><Icon n={t.icon} />{t.label}</button
          >
        {/each}
      </Popover>
    </div>
    <button type="button" class="ghost sq keysbtn" aria-label="Keyboard shortcuts" title="Keyboard shortcuts (?)" aria-keyshortcuts="?" onclick={onhelp}><Icon n="help" /></button>
  </div>
</header>

<style>
  .toolbar {
    /* A size container is also a stacking context: lift it so its menus open over the view. */
    container: toolbar / inline-size;
    position: relative;
    z-index: 50;
    flex: none;
    height: var(--toolbar-h);
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 16px;
    background: var(--surface);
    border-bottom: 1px solid var(--border);
  }
  .lx { display: contents; }

  .brand { display: flex; align-items: center; gap: 8px; font-weight: 700; font-size: 16px; }
  .repo {
    display: inline-flex;
    align-items: center;
    min-height: 36px;
    max-width: 16rem;
    padding: 0 11px;
    border: 1px solid var(--border);
    border-radius: 8px;
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .views { display: flex; align-self: stretch; margin-left: 10px; }
  .views > .anchor { display: flex; }
  .views > a, .tab {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 14px;
    color: var(--muted);
    font-weight: 500;
    border: 0 solid transparent;
    border-width: 2px 0;
    border-radius: 0;
    white-space: nowrap;
  }
  .views > a:hover, .tab:hover { color: var(--text); }
  .views > a.on, .tab.on { color: var(--text); border-bottom-color: var(--accent); }

  .toolbar :global(.menu) { left: 0; right: auto; min-width: 230px; }
  .toolbar :global(.menu p) { padding: 6px 8px 10px; font-size: 13px; color: var(--muted); }
  .toolbar :global(.menu > :is(a, button)) { display: flex; width: 100%; gap: 10px; align-items: center; min-height: 40px; padding: 8px; border-radius: 8px; text-align: left; }
  .toolbar :global(.menu > :is(a, button):hover) { background: var(--surface-3); }
  .toolbar :global(.menu > :is(a, button).on) { background: var(--accent-soft); }
  .toolbar .lx:last-child :global(.menu) { left: auto; right: 0; min-width: 200px; }

  .searchbtn { display: flex; flex: none; align-items: center; gap: 8px; width: 210px; min-height: 36px; padding: 0 8px 0 11px; border-radius: 8px; border: 1px solid var(--border); background: var(--surface-2); color: var(--muted); }
  .searchbtn span { flex: 1; text-align: left; }
  .searchbtn:hover { border-color: var(--border-strong); color: var(--text); }

  .tools { display: flex; align-items: center; gap: var(--space-2); }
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

  /* When the row is short of room, the canvas tools show as icons: each label is hidden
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
  }
  @media (max-width: 1000px) {
    .searchbtn { width: 36px; padding: 0; justify-content: center; }
    .searchbtn span, .searchbtn kbd { display: none; }
  }
  /* The views go to a row of their own, and so do the canvas tools. */
  @media (max-width: 860px) {
    .toolbar { flex-wrap: wrap; align-content: flex-start; padding: 8px 12px 0; gap: 0 8px; }
    .brand { min-height: 36px; }
    .repo { max-width: 9rem; }
    .views { order: 9; width: calc(100% + 24px); min-height: 47px; margin: 8px -12px 0; border-top: 1px solid var(--border); align-self: auto; }
    .views > * { flex: 1; }
    .views > a, .tab { justify-content: center; width: 100%; }
    .toolbar .views :global(.menu) { left: auto; right: 8px; }
    .tooled { height: auto; }
    .tools { order: 8; position: relative; width: 100%; padding-top: 8px; }
    /* Their menus open below the row, where there is room for them. */
    .tools :global(.pop) { position: static; }
    .tools :global(.pop > .panel) { left: 0; right: auto; max-width: 100%; }
    .keysbtn { display: none; }
  }
</style>
