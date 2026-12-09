<script lang="ts">
  // The toolbar's Export button: the visible canvas as PNG or SVG, and the
  // filtered graph as Cairn JSON (`exportGraph`).
  import { get } from "../../api/client";
  import { useWorkspace } from "../../lib/workspace";
  import { filters } from "../filters/panel/filter.svelte";
  import { toGraphFilter } from "../filters/panel/filter";
  import Popover from "../filters/panel/Popover.svelte";
  import { fileName, saveText, saveUrl } from "./download";
  import { exportGraph } from "./graph";
  import { canvasElement, canvasImage, type ImageFormat } from "./image";

  const ws = useWorkspace();

  let busy = $state<string | null>(null);
  let error = $state<string | null>(null);
  let done = $state<string | null>(null);

  async function repoName(): Promise<string> {
    try {
      return (await get("/api/repo")).name;
    } catch {
      return "cairn";
    }
  }

  async function run(what: string, job: () => Promise<string>, close: () => void) {
    busy = what;
    error = null;
    done = null;
    try {
      done = await job();
      close();
    } catch (e) {
      error = e instanceof Error ? e.message : `could not export ${what}`;
    } finally {
      busy = null;
    }
  }

  async function image(format: ImageFormat): Promise<string> {
    const el = canvasElement();
    if (!el) throw new Error("There is no canvas on screen; open Explore first.");
    const [url, name] = await Promise.all([canvasImage(el, format), repoName()]);
    const file = fileName(`${name}-${ws.scope?.label ?? "canvas"}`, format);
    saveUrl(url, file);
    return file;
  }

  async function json(): Promise<string> {
    const g = await exportGraph(toGraphFilter(filters.values, ws.hidden));
    const file = fileName(`${g.name}-graph`, "json");
    saveText(JSON.stringify(g, null, 2), file);
    return `${file}: ${g.nodes.length.toLocaleString("en")} nodes, ${g.edges.length.toLocaleString("en")} links`;
  }
</script>

{#snippet icon()}
  <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 2v8M4.8 7L8 10.2 11.2 7M2.5 12.5h11" /></svg>
{/snippet}

<Popover label="Export" width="17rem" {icon}>
  {#snippet children(close)}
    <ul class="items">
      <li>
        <button type="button" disabled={busy !== null} onclick={() => run("PNG", () => image("png"), close)}>
          <span class="t">PNG image</span>
          <span class="d">The canvas as it is on screen</span>
        </button>
      </li>
      <li>
        <button type="button" disabled={busy !== null} onclick={() => run("SVG", () => image("svg"), close)}>
          <span class="t">SVG image</span>
          <span class="d">The same, as a vector picture</span>
        </button>
      </li>
      <li>
        <button type="button" disabled={busy !== null} onclick={() => run("JSON", json, close)}>
          <span class="t">Graph as JSON</span>
          <span class="d">The nodes and links the filter keeps</span>
        </button>
      </li>
    </ul>
    {#if busy}<p class="note" role="status">Exporting {busy}</p>{/if}
    {#if error}<p class="note error" role="alert">{error}</p>{/if}
  {/snippet}
</Popover>
{#if done}<span class="sr" role="status">Saved {done}</span>{/if}

<style>
  .items { list-style: none; margin: 0; padding: 0; display: grid; gap: 2px; }
  .items button {
    width: 100%;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    padding: 0.5rem 0.65rem;
    background: transparent;
    border-color: transparent;
    text-align: left;
  }
  .items button:hover:not(:disabled) { background: var(--surface-2); border-color: var(--border); }
  .t { font-weight: 600; }
  .d { font-size: var(--text-sm); color: var(--muted); }
  .note { margin: var(--space-2) 0 0; font-size: var(--text-sm); color: var(--muted); }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
</style>
