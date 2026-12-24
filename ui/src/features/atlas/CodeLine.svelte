<script lang="ts">
  import type { Codebase, CodeFile } from "../../lib/atlas/codebase";
  import { linesOf } from "../../lib/atlas/texts";
  import Line from "../../lib/atlas/ui/Line.svelte";

  /** The line itself, so that nobody has to look for it in the code. */
  let { cb, file, line }: { cb: Codebase; file: CodeFile; line: number } = $props();
  const EMPTY = " ";
  let text = $state<string | null>(null);
  $effect(() => {
    let current = true;
    text = null;
    linesOf(cb, file).then(
      (lines) => current && (text = (lines[line - 1] ?? []).map(([, t]) => t).join("").trim()),
      // The code under the map says what went wrong.
      () => {},
    );
    return () => (current = false);
  });
</script>

<pre class="hopline"><span>{line}</span><code>{#if text}<Line {text} path={file.path} />{:else}{EMPTY}{/if}</code></pre>
