<script lang="ts">
  import { post, type Schemas } from "../../api/client";
  import Dialog from "./Dialog.svelte";
  import { MAX_BYTES, previewImport, type ImportPreview, type ProgressExport } from "./transfer";

  interface Props {
    onclose: () => void;
    /** Called once the server has taken a file, so the page can reload. */
    ondone?: () => void;
    send?: (body: ProgressExport) => Promise<Schemas["ProgressImportResult"]>;
  }
  let { onclose, ondone, send = (b) => post("/api/progress/import", b) }: Props = $props();

  let preview = $state<ImportPreview | null>(null);
  let problem = $state<string | null>(null);
  let result = $state<Schemas["ProgressImportResult"] | null>(null);
  let busy = $state(false);

  let chosen = 0;

  async function choose(e: Event) {
    const mine = ++chosen;
    preview = null;
    problem = null;
    const input = e.currentTarget as HTMLInputElement;
    const f = input.files?.[0];
    if (!f) return;
    try {
      if (f.size > MAX_BYTES) previewImport("", f.size); // refuses before the file is read
      const p = previewImport(await f.text(), f.size);
      if (mine === chosen) preview = p;
    } catch (err) {
      if (mine === chosen) problem = err instanceof Error ? err.message : String(err);
    }
  }

  async function confirm() {
    if (!preview || busy) return;
    busy = true;
    problem = null;
    try {
      result = await send(preview.body);
      preview = null;
      ondone?.();
    } catch (err) {
      problem = err instanceof Error ? err.message : String(err);
    } finally {
      busy = false;
    }
  }
</script>

<Dialog title="Import progress" {onclose}>
  {#if result}
    <p role="status">
      Added {result.added}, updated {result.updated}, kept {result.kept}, unknown {result.unknown}.
    </p>
    <p class="muted">Unknown records are for steps this checkout does not have; they were not stored.</p>
    <div class="actions"><button type="button" class="primary" onclick={onclose}>Close</button></div>
  {:else}
    <label class="field">
      A progress file
      <input type="file" accept="application/json,.json" onchange={choose} />
    </label>
    {#if problem}<p class="muted" role="alert">{problem}</p>{/if}
    {#if preview}
      <dl>
        <dt>Name typed into it</dt><dd>{preview.learner || "(no name)"}</dd>
        <dt>Date</dt><dd>{preview.exportedOn || "(none)"}</dd>
        <dt>Records</dt><dd>{preview.records}</dd>
      </dl>
      <p>
        This adds to your own progress and cannot be undone. If this is someone else's file, cancel;
        a lead reads such files in the team view.
      </p>
    {/if}
    <div class="actions">
      <button type="button" onclick={onclose}>Cancel</button>
      <button type="button" class="primary" disabled={!preview || busy} onclick={confirm}>Import</button>
    </div>
  {/if}
</Dialog>

<style>
  .field { display: flex; flex-direction: column; gap: var(--space-1); }
  dl { display: grid; grid-template-columns: max-content 1fr; gap: var(--space-1) var(--space-3); margin: 0; }
  dd { margin: 0; }
  .actions { display: flex; gap: var(--space-2); justify-content: flex-end; }
  p { margin: 0; }
  .primary { background: var(--accent); color: var(--accent-text); }
</style>
