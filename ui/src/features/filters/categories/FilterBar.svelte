<script lang="ts">
  import type { Snippet } from "svelte";
  import type { Schemas } from "../../../api/client";
  import { CATEGORIES, useWorkspace, type Category, type Granularity, type WorkspaceData } from "../../../lib/workspace";

  // `controls` renders before the granularity switch (App puts the mode switch there).
  let { data, controls }: { data: WorkspaceData; controls?: Snippet } = $props();
  const ws = useWorkspace();

  let counts = $state<Schemas["CategoryCount"][]>([]);
  // The chips count the scope on screen: the open item, or everything (the repository, or the system).
  // In a system a repository is a scope like a package; only the system item means everything.
  const inSystem = $derived(ws.trail[0]?.level === "system");
  const scopeId = $derived.by(() => {
    const s = ws.scope;
    if (!s || s.level === "system") return undefined;
    // An area has no hierarchy item of its own: in a system its repository is the scope.
    if (s.level === "area") return inSystem ? ws.trail.find((c) => c.level === "repo")?.id : undefined;
    return s.level === "repo" && !inSystem ? undefined : s.id;
  });
  $effect(() => {
    let live = true;
    counts = [];
    data.hierarchy(scopeId).then(
      (v) => live && (counts = v.item.counts ?? []),
      () => {},
    );
    return () => (live = false);
  });

  const label: Record<Category, string> = {
    code: "Code",
    config: "Config",
    docs: "Docs",
    infra: "Infra",
    data: "Data",
    test: "Tests",
  };
  const modes: { id: Granularity; label: string; hint: string }[] = [
    { id: "files", label: "Files", hint: "Show files only" },
    { id: "symbols", label: "+ Symbols", hint: "Show files and the symbols inside them" },
  ];

  // Categories of this scope, in the contract's order.
  // A hidden category keeps its chip, so it can be shown again from any scope.
  const present = $derived(CATEGORIES.filter((c) => ws.hidden.includes(c) || counts.some((n) => n.category === c)));
  const countOf = (c: Category) => {
    const n = counts.find((x) => x.category === c);
    return ws.granularity === "files" ? (n?.files ?? 0) : (n?.files ?? 0) + (n?.symbols ?? 0);
  };
</script>

<div class="filters">
  <div class="chips" role="group" aria-label="File categories">
    {#each present as c (c)}
      {@const on = !ws.hidden.includes(c)}
      <button type="button" class="chip" data-category={c} aria-pressed={on} onclick={() => ws.toggleCategory(c)}>
        <span class="dot" aria-hidden="true"></span>
        <span>{label[c]}</span>
        <span class="n">{countOf(c)}</span>
      </button>
    {/each}
  </div>
  <div class="end">
    {@render controls?.()}
    <div class="seg" role="group" aria-label="Granularity">
      {#each modes as m (m.id)}
        <button type="button" title={m.hint} aria-pressed={ws.granularity === m.id} onclick={() => ws.setGranularity(m.id)}>
          {m.label}
        </button>
      {/each}
    </div>
  </div>
</div>

<style>
  .filters {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-2) var(--space-4);
    background: var(--surface);
    border-bottom: 1px solid var(--border);
  }
  .end { display: flex; align-items: center; gap: var(--space-3); }
  .chips { display: flex; flex-wrap: wrap; gap: var(--space-2); }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: 0.2rem 0.65rem;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--text);
    font-size: var(--text-sm);
    cursor: pointer;
  }
  .chip:hover { border-color: var(--border-strong); }
  .chip .dot { width: 0.5rem; height: 0.5rem; border-radius: 50%; background: var(--accent); }
  .chip .n { color: var(--muted); font-variant-numeric: tabular-nums; }
  .chip[aria-pressed="false"] { color: var(--faint); background: transparent; border-style: dashed; }
  .chip[aria-pressed="false"] .dot { background: transparent; box-shadow: inset 0 0 0 1.5px var(--faint); }
  .chip[aria-pressed="false"] span:nth-child(2) { text-decoration: line-through; }
  .chip:focus-visible, .seg button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .chip[data-category="config"] .dot { background: var(--warn); }
  .chip[data-category="docs"] .dot { background: var(--syn-fn); }
  .chip[data-category="infra"] .dot { background: var(--syn-keyword); }
  .chip[data-category="data"] .dot { background: var(--syn-number); }
  .chip[data-category="test"] .dot { background: var(--syn-string); }
  .chip[aria-pressed="false"] .dot { background: transparent !important; }

  .seg { display: flex; gap: 2px; padding: 2px; border: 1px solid var(--border); border-radius: var(--radius); background: var(--bg); }
  .seg button {
    padding: 0.15rem 0.7rem;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--muted);
    font-size: var(--text-sm);
    cursor: pointer;
  }
  .seg button:hover { color: var(--text); }
  .seg button[aria-pressed="true"] { background: var(--surface-3); color: var(--accent); }
</style>
