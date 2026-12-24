<script lang="ts">
  import type { TrailFlow } from "../codebase";
  import Prose from "../ui/Prose.svelte";

  /** The ways a flow can go, side by side: when each applies, how far they are the same, and where they end up. */
  interface Props {
    flow: TrailFlow;
    /** The way that is shown elsewhere on the page. */
    now?: string;
    onpick?: (way: string) => void;
  }
  let { flow, now, onpick }: Props = $props();

  const usual = $derived(flow.ways[0]!.steps);
  function count(steps: readonly string[], i: number): string {
    if (!i) return String(steps.length);
    let same = 0;
    while (same < steps.length && steps[same] === usual[same]) same++;
    return `${steps.length}, the first ${same} are the same`;
  }
  const rows = $derived([
    ...(flow.ways.some((w) => w.when.length) ? [{ title: "When?", cells: flow.ways.map((w) => (w.when.length ? `${w.when.join(". ")}.` : "")) }] : []),
    { title: "How many steps?", cells: flow.ways.map((w, i) => count(w.steps, i)) },
    ...flow.comparisons.map((c) => ({ title: c.question, cells: c.answers })),
  ]);
</script>

<div class="tablewrap ways">
  <table>
    <thead>
      <tr>
        <td></td>
        {#each flow.ways as w (w.id)}
          <th scope="col" class:on={now === w.id}>{#if onpick}<button type="button" class="link" aria-pressed={now === w.id} onclick={() => onpick(w.id)}>{w.title}</button>{:else}{w.title}{/if}</th>
        {/each}
      </tr>
    </thead>
    <tbody>
      {#each rows as r (r.title)}
        <tr>
          <th scope="row">{r.title}</th>
          {#each flow.ways as w, i (w.id)}
            <td class:on={now === w.id} class:same={i > 0 && r.cells[i] === r.cells[0]}><Prose text={r.cells[i] ?? ""} /></td>
          {/each}
        </tr>
      {/each}
    </tbody>
  </table>
</div>
