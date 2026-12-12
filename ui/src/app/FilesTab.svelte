<script lang="ts">
  import { untrack } from "svelte";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import type { Schemas } from "../api/client";
  import { nodeHash, useWorkspace, type Crumb, type WorkspaceData } from "../lib/workspace";

  type Item = Schemas["HierarchyItem"];
  type View = Schemas["HierarchyView"];
  interface Row {
    item: Item;
    kind: Schemas["NodeKind"] | null;
  }
  type Loaded = { rows: Row[] } | { error: string } | "loading";

  let { data }: { data: WorkspaceData } = $props();
  const ws = useWorkspace();

  const expanded = new SvelteSet<string>();
  const children = new SvelteMap<string, Loaded>();
  let roots = $state<Loaded>("loading");
  /** Show the whole repository instead of the scope. Reset when the scope changes. */
  let whole = $state(false);
  let lastScope: string | null = null;

  const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

  function rowsOf(v: View): Row[] {
    const kinds = new Map(v.nodes.map((n) => [n.id, n.kind]));
    return v.children.map((item) => ({ item, kind: item.node ? (kinds.get(item.node) ?? null) : null }));
  }

  /** The rows at the top of the tree for a scope; the repository root skips a lone package. */
  async function rootsFor(scope: Crumb | null): Promise<Row[]> {
    // In a system the repositories are the top folders; one repository opens like a lone package.
    if (scope?.level === "repo" && inSystem) return rowsOf(await loneIn(await data.hierarchy(scope.id)));
    if (!scope || scope.level === "system" || scope.level === "repo") {
      return rowsOf(await loneIn(await data.hierarchy()));
    }
    if (scope.level === "area") {
      const repo = await data.repo();
      const area = repo.areas.find((a) => a.id === scope.id);
      if (!area) return [];
      const views = await Promise.all(area.members.map((m) => data.hierarchy(m)));
      return views.map((v) => {
        const kind = v.item.node ? (v.nodes.find((n) => n.id === v.item.node)?.kind ?? null) : null;
        return { item: v.item, kind };
      });
    }
    return rowsOf(await data.hierarchy(scope.id));
  }

  /** The root's only package, opened in its place; the view itself otherwise. */
  async function loneIn(top: View): Promise<View> {
    const only = top.children.length === 1 ? top.children[0]! : null;
    return only && only.level === "package" ? data.hierarchy(only.id) : top;
  }

  /** The root of the breadcrumb is a system: its first step below it is a repository. */
  const inSystem = $derived(ws.trail[0]?.level === "system");
  /** The step stands for everything: the system, or the only repository. */
  const isTop = (c: Crumb | null) => c !== null && (c.level === "system" || (c.level === "repo" && !inSystem));

  /** The container the tree starts from: the scope, or the folder around a file, so its neighbours show. */
  const container = $derived.by(() => {
    for (let i = ws.trail.length - 1; i >= 0; i--) {
      const c = ws.trail[i]!;
      if (c.level !== "file" && c.level !== "symbol") return c;
    }
    return null;
  });
  const shownScope = $derived(whole ? null : container);

  $effect(() => {
    const key = container?.id ?? null;
    if (key !== lastScope) {
      lastScope = key;
      whole = false;
    }
  });

  $effect(() => {
    const scope = shownScope;
    let current = true;
    roots = "loading";
    rootsFor(scope).then(
      (rows) => current && (roots = { rows }),
      (e) => current && (roots = { error: message(e) }),
    );
    return () => (current = false);
  });

  // Open the folders on the way to the selection.
  $effect(() => {
    const ids = ws.trail
      .filter((c, i, all) => c.level !== "system" && !isTop(c) && c.level !== "area" && !(c.level === "symbol" && i === all.length - 1))
      .map((c) => c.id);
    untrack(() => ids.forEach(open));
  });

  function load(id: string) {
    const have = children.get(id);
    if (have && have !== "loading" && !("error" in have)) return;
    children.set(id, "loading");
    data.hierarchy(id).then(
      (v) => children.set(id, { rows: rowsOf(v) }),
      (e) => children.set(id, { error: message(e) }),
    );
  }

  function open(id: string) {
    expanded.add(id);
    load(id);
  }

  function toggle(id: string) {
    if (expanded.has(id)) expanded.delete(id);
    else open(id);
  }

  const ICON: Record<string, string> = {
    repo: "M2.5 5.5L8 2.5l5.5 3v5L8 13.5l-5.5-3zM2.5 5.5L8 8.5l5.5-3M8 8.5v5",
    package: "M2.5 5.5L8 2.5l5.5 3v5L8 13.5l-5.5-3zM2.5 5.5L8 8.5l5.5-3M8 8.5v5",
    module: "M2 4.5h4l1.2 1.5H14v6.5H2z",
    file: "M4 1.8h5l3 3v9.4H4zM9 1.8v3h3",
    symbol: "M5 3.5C3.5 3.5 3.5 5 3.5 6S2.5 8 2.5 8s1 .5 1 2-.1 2.5 1.5 2.5M11 3.5c1.5 0 1.5 1.5 1.5 2.5s1 2 1 2-1 .5-1 2 .1 2.5-1.5 2.5",
  };
  const KIND: Partial<Record<Schemas["NodeKind"], string>> = {
    function: "fn", method: "fn", struct: "struct", enum: "enum", variant: "var", trait: "trait", impl: "impl",
    const: "const", type: "type", macro: "macro", test: "test", module: "mod",
  };
</script>

<div class="files">
  <div class="head">
    <span class="title">{shownScope && !isTop(shownScope) ? shownScope.label : inSystem ? "System" : "Repository"}</span>
    {#if container && !isTop(container)}
      <button type="button" class="ghost small" aria-pressed={whole} onclick={() => (whole = !whole)}>
        {whole ? `Only ${container.label}` : inSystem ? "Whole system" : "Whole repository"}
      </button>
    {/if}
  </div>

  {#if roots === "loading"}
    <p class="muted" role="status">Loading files...</p>
  {:else if "error" in roots}
    <p class="error" role="alert">Could not list the files: {roots.error}</p>
  {:else if roots.rows.length === 0}
    <p class="muted">Nothing here.</p>
  {:else}
    {@render tree(roots.rows, 0)}
  {/if}
</div>

{#snippet tree(rows: Row[], depth: number)}
  <ul class="tree" aria-label={depth === 0 ? "Files" : undefined}>
    {#each rows as r (r.item.id)}
      {@const item = r.item}
      {@const isOpen = expanded.has(item.id)}
      {@const sub = children.get(item.id)}
      <li>
        <div class="row" class:current={item.node !== null && item.node === ws.selection} style:--depth={depth}>
          {#if item.children.length}
            <button
              type="button"
              class="twisty"
              aria-expanded={isOpen}
              aria-label="{isOpen ? 'Collapse' : 'Expand'} {item.label}"
              onclick={() => toggle(item.id)}
            >
              <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M6 4l4 4-4 4" /></svg>
            </button>
          {:else}
            <span class="twisty" aria-hidden="true"></span>
          {/if}
          {#if item.level === "symbol" && r.kind && KIND[r.kind]}
            <span class="kind" aria-hidden="true">{KIND[r.kind]}</span>
          {:else}
            <svg class="ico {item.level}" viewBox="0 0 16 16" aria-hidden="true"><path d={ICON[item.level] ?? ICON.file} /></svg>
          {/if}
          {#if item.node}
            <a href={nodeHash(item.node)} aria-current={item.node === ws.selection ? "true" : undefined}>{item.label}</a>
          {:else}
            <button type="button" class="name" aria-expanded={isOpen} onclick={() => toggle(item.id)}>{item.label}</button>
          {/if}
          {#if item.children.length && item.level !== "symbol"}<span class="count">{item.children.length}</span>{/if}
        </div>
        {#if isOpen}
          {#if sub === undefined || sub === "loading"}
            <p class="muted sub" style:--depth={depth + 1}>Loading...</p>
          {:else if "error" in sub}
            <p class="error sub" style:--depth={depth + 1}>{sub.error}</p>
          {:else}
            {@render tree(sub.rows, depth + 1)}
          {/if}
        {/if}
      </li>
    {/each}
  </ul>
{/snippet}

<style>
  .head { display: flex; align-items: center; justify-content: space-between; gap: var(--space-2); margin-bottom: var(--space-3); }
  .title { font-weight: 600; font-family: var(--mono); font-size: var(--text-sm); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .small { padding: 0.15rem 0.5rem; font-size: var(--text-xs); color: var(--muted); }
  .tree { list-style: none; margin: 0; padding: 0; }
  .row {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.15rem 0.4rem 0.15rem calc(0.25rem + var(--depth) * 1rem);
    border-radius: var(--radius-sm);
    font-size: var(--text-sm);
    min-height: 1.85rem;
  }
  .row:hover { background: var(--surface-2); }
  .row.current { background: var(--accent-soft); box-shadow: inset 2px 0 0 var(--accent); }
  .twisty {
    width: 1.25rem;
    height: 1.25rem;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--faint);
    justify-content: center;
    flex: none;
  }
  .twisty:hover:not(:disabled) { background: transparent; color: var(--text); }
  .twisty svg { width: 0.8rem; height: 0.8rem; fill: none; stroke: currentColor; stroke-width: 1.8; transition: transform 120ms var(--ease); }
  .twisty[aria-expanded="true"] svg { transform: rotate(90deg); }
  .ico { width: 0.95rem; height: 0.95rem; fill: none; stroke: var(--muted); stroke-width: 1.3; stroke-linejoin: round; flex: none; }
  .ico.module, .ico.package, .ico.repo { stroke: var(--accent); }
  .kind {
    font-family: var(--mono);
    font-size: 0.625rem;
    color: var(--accent);
    background: var(--accent-soft);
    border-radius: 3px;
    padding: 0 0.25rem;
    min-width: 1.6rem;
    text-align: center;
    flex: none;
  }
  a, .name {
    color: var(--text);
    font-family: var(--mono);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  a:hover { color: var(--accent); text-decoration: none; }
  a[aria-current="true"] { color: var(--accent); font-weight: 600; }
  .name { padding: 0; border: 0; background: none; font-size: inherit; display: block; text-align: left; }
  .name:hover:not(:disabled) { background: none; color: var(--accent); }
  .count { margin-left: auto; color: var(--faint); font-size: var(--text-xs); font-variant-numeric: tabular-nums; }
  .sub { padding-left: calc(1.9rem + var(--depth) * 1rem); font-size: var(--text-xs); margin: 0.2rem 0; }
</style>
