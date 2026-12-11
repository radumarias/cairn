<script lang="ts">
  import { post } from "../../api/client";
  import Dialog from "./Dialog.svelte";
  import {
    countsLine,
    downloadFile,
    exportFileName,
    rememberedName,
    rememberName,
    type ProgressExport,
  } from "./transfer";

  interface Props {
    onclose: () => void;
    /** Ask the server for the file; it changes nothing. */
    build?: (options: { learner: string; wrong_answers: boolean }) => Promise<ProgressExport>;
    save?: (filename: string, text: string) => void;
  }
  let {
    onclose,
    build = (o) => post("/api/progress/export", o),
    save = downloadFile,
  }: Props = $props();

  let name = $state(rememberedName());
  let wrong = $state(false);
  let file = $state<ProgressExport | null>(null);
  let error = $state<string | null>(null);
  let asked = 0;
  let pending = $state(true);

  // The JSON shown is what the server wrote for exactly these two inputs; Save waits for it.
  $effect(() => {
    const options = { learner: name.trim(), wrong_answers: wrong };
    const mine = ++asked;
    // The old file stays on screen while the new one is made; Save waits.
    pending = true;
    error = null;
    build(options).then(
      (f) => {
        if (mine !== asked) return;
        file = f;
        pending = false;
      },
      (e) => {
        if (mine !== asked) return;
        file = null;
        error = e instanceof Error ? e.message : String(e);
        pending = false;
      },
    );
  });

  const json = $derived(file ? JSON.stringify(file, null, 2) : "");

  function doSave() {
    if (!file || pending) return;
    rememberName(file.learner);
    save(exportFileName(file.learner), json);
    onclose();
  }
</script>

<Dialog title="Export progress" {onclose}>
  <label class="field">
    Your name (optional)
    <input type="text" bind:value={name} maxlength="64" autocomplete="off" />
  </label>
  <label class="check">
    <input type="checkbox" bind:checked={wrong} />
    Include wrong answers
  </label>

  {#if error}
    <p class="muted" role="alert">The file could not be made: {error}</p>
  {:else if !file}
    <p class="muted">Making the file...</p>
  {:else}
    <p class="counts">{countsLine(file.progress)}. The date is in UTC.</p>
    <pre class="json" aria-label="The file that will be saved">{json}</pre>
    <p><strong>This is everything in the file.</strong></p>
    <p class="muted">
      It holds the names of files and symbols of this repository. Whoever you share it with
      outside your team learns those names. Nothing is sent anywhere: the browser saves it as
      <code>{exportFileName(file.learner)}</code>.
    </p>
  {/if}

  <div class="actions">
    <button type="button" onclick={onclose}>Cancel</button>
    <button type="button" class="primary" disabled={!file || pending} onclick={doSave}>Save</button>
  </div>
</Dialog>

<style>
  .field { display: flex; flex-direction: column; gap: var(--space-1); }
  .check { display: flex; gap: var(--space-2); align-items: center; }
  .json { margin: 0; padding: var(--space-3); max-height: 16rem; overflow: auto; background: var(--surface-2); border-radius: var(--radius); font-family: var(--mono); font-size: var(--text-sm); }
  .actions { display: flex; gap: var(--space-2); justify-content: flex-end; }
  p { margin: 0; }
  .primary { background: var(--accent); color: var(--accent-text); }
</style>
