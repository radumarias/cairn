<script lang="ts">
  import { bare } from "../../../lib/atlas/text";
  import Icon from "../../../lib/atlas/ui/Icon.svelte";
  import Prose from "../../../lib/atlas/ui/Prose.svelte";
  import type { Table, TablesData } from "./data";
  import Head from "./Head.svelte";
  import { shorter } from "./say";
  import type { DrawingProps } from ".";

  /** The tables of a database, and what puts a row into them. */
  let { drawing, onshow }: DrawingProps = $props();
  const d = $derived(drawing.data as TablesData);

  let chosen = $state<number | null>(null);
  /** The tables that have been written to. */
  let written = $state.raw<string[]>([]);
  let pointed = $state.raw<{ table: string; column: Table["columns"][number] } | null>(null);
  const act = $derived(chosen === null ? null : d.acts[chosen]);

  function press(i: number) {
    chosen = i;
    const { table, rows } = d.acts[i]!;
    if (table && rows && !written.includes(table)) written = [...written, table];
  }
  function point(table: string, column: Table["columns"][number]) {
    chosen = null;
    pointed = { table, column };
  }
  /** Whether the rows of a table hold an id that is no longer right. */
  const lost = (t: Table) => !!act?.breaks && written.includes(t.name) && t.columns.some((c) => c.from === act.breaks);
</script>

<Head title={d.title} text={d.text} />
<div class="picks" role="group" aria-label="What you do">
  {#each d.acts as a, i (i)}<button type="button" class="chip" class:sel={chosen === i} aria-pressed={chosen === i} onclick={() => press(i)}>{a.title}</button>{/each}
</div>
<p class="told3" aria-live="polite">
  {#if act}<Prose text={act.text} />{:else if pointed}<code>{pointed.column.name}</code>: <Prose text={pointed.column.text} />{:else}Nothing has happened yet. Point at a column to see what it holds.{/if}
</p>
<div class="tabs4">
  {#each d.tables as t (t.name)}
    <section class="tb" class:hot={act?.table === t.name} class:lost={lost(t)}>
      <h4><code>{t.name}</code><span>{t.text}</span></h4>
      <ul>
        {#each t.columns as c (c.name)}
          {@const show = () => point(t.name, c)}
          <li>
            <button type="button" class:key={c.key} class:link2={c.from} class:on={pointed?.table === t.name && pointed.column === c} title={bare(c.text)} onpointerenter={show} onfocus={show} onclick={show}><code>{c.name}</code>{#if c.from}<em>{c.from}</em>{/if}</button>
          </li>
        {/each}
      </ul>
      {#if written.includes(t.name) && t.rows.length}
        <div class="rows2">{#each t.rows as r, i (i)}<p>{#each r as v, k (k)}<code title={v}>{shorter(v, 22, 10, 9)}</code>{/each}</p>{/each}</div>
      {:else}
        <p class="empty2">no rows</p>
      {/if}
      {#if t.at}{@const at = t.at}<button type="button" class="link" onclick={() => onshow(at)}><Icon n="code" s={14} />What writes it</button>{/if}
    </section>
  {/each}
</div>
{#if d.note}<p class="small"><Prose text={d.note} /></p>{/if}
