<script lang="ts">
  import type { Component } from "svelte";
  import { go, stopHref } from "../../../../lib/atlas/address";
  import type { Codebase } from "../../../../lib/atlas/codebase";
  import type { DrawingProps } from "..";
  import type { FormsData, FormsStop } from "../data";
  import Answer from "./Answer.svelte";
  import Entry from "./Entry.svelte";
  import type { FormProps } from "./forms";
  import Lesson from "./Lesson.svelte";
  import Node from "./Node.svelte";
  import Path from "./Path.svelte";
  import Prompt from "./Prompt.svelte";
  import Row from "./Row.svelte";
  import Source from "./Source.svelte";

  /**
   * One function in the forms it takes on its way to a reader. The entry, the
   * message, the row and the sentences were recorded from a real run; the id
   * and the line numbers keep their colours through all of them. At a stop the
   * numbers lead to the other stops, on the chapter's page they change the form.
   */
  let { cb, chapter, drawing, onshow, sheet = false }: DrawingProps = $props();
  const f = $derived(chapter.drawing!.data as FormsData);

  const FORMS: Record<string, Component<FormProps & { cb: Codebase }>> = { source: Source, entry: Entry, node: Node, path: Path, prompt: Prompt, answer: Answer, row: Row, lesson: Lesson };
  const names = $derived(f.names.filter((n) => Object.hasOwn(FORMS, n.id)));
  /** On the page: the node to begin with, the form that both programs have a hand in. */
  let chosen = $state("node");
  const wanted = $derived(sheet ? chosen : (drawing.data as FormsStop).show);
  const at = $derived(Math.max(0, names.findIndex((n) => n.id === wanted)));
  const id = $derived(names[at]!.id);
  const Form = $derived(FORMS[id]!);

  function choose(form: string) {
    const stop = chapter.stops.find((s) => s.drawing?.kind === "forms" && (s.drawing.data as FormsStop).show === form);
    if (sheet || !stop) chosen = form;
    else go(stopHref(stop.id));
  }
</script>

<div class="dia idea forms">
  <ol class="strip" aria-label="The forms" style:--forms={names.length}>
    {#each names as n, i (n.id)}
      <li class={i < at ? "past" : i === at ? "now" : ""}><button type="button" aria-current={i === at ? "step" : undefined} onclick={() => choose(n.id)}><i>{i + 1}</i><span>{n.title}</span></button></li>
    {/each}
  </ol>
  {#key id}<div class="form"><Form {cb} {f} {onshow} /></div>{/key}
</div>
