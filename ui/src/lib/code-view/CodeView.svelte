<script lang="ts">
  import { syntaxHighlighting } from "@codemirror/language";
  import { Compartment, EditorState, RangeSetBuilder } from "@codemirror/state";
  import { Decoration, EditorView, lineNumbers } from "@codemirror/view";
  import { onMount } from "svelte";
  import { codeHighlightStyle } from "../theme/code";
  import { languageFor } from "./language";
  import type { Citation } from "./types";

  interface Props {
    /** Repository text. Shown as plain text; it is never parsed as HTML. */
    text: string;
    /** The file, for syntax highlighting and for citations. */
    file: string;
    /** The line number of the first line of `text`. */
    firstLine?: number;
    /** Lines to highlight and scroll to, 1-based and inclusive, in file numbering. */
    highlight?: { start: number; end: number } | null;
    /** Called with the file and line when the reader clicks a line. */
    oncite?: (citation: Citation) => void;
  }

  let { text, file, firstLine = 1, highlight = null, oncite }: Props = $props();

  let host: HTMLDivElement;
  let view: EditorView | undefined;
  const dynamic = new Compartment();

  const hlLine = Decoration.line({ class: "cm-hl-line" });

  function dynamicExtensions() {
    const first = firstLine;
    const range = highlight;
    return [
      lineNumbers({
        formatNumber: (n) => String(n + first - 1),
        domEventHandlers: {
          click: (v, block) => {
            cite(v.state.doc.lineAt(block.from).number);
            return true;
          },
        },
      }),
      EditorView.decorations.of((v) => {
        const b = new RangeSetBuilder<Decoration>();
        if (range) {
          const doc = v.state.doc;
          const from = Math.max(1, range.start - first + 1);
          const to = Math.min(doc.lines, range.end - first + 1);
          for (let n = from; n <= to; n++) b.add(doc.line(n).from, doc.line(n).from, hlLine);
        }
        return b.finish();
      }),
      languageFor(file),
    ];
  }

  function cite(docLine: number) {
    oncite?.({ file, line: docLine + firstLine - 1 });
  }

  function scrollToHighlight() {
    if (!view || !highlight) return;
    const n = Math.min(view.state.doc.lines, Math.max(1, highlight.start - firstLine + 1));
    const from = view.state.doc.line(n).from;
    // Scroll the editor only: `EditorView.scrollIntoView` also scrolls every scrolling ancestor (the side panel).
    view.requestMeasure({
      read: (v) => v.lineBlockAt(from).top,
      write: (top, v) => {
        v.scrollDOM.scrollTop = Math.max(0, top - 24);
      },
    });
  }

  onMount(() => {
    view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: text,
        extensions: [
          EditorState.readOnly.of(true),
          EditorState.lineSeparator.of("\n"),
          EditorView.editable.of(false),
          syntaxHighlighting(codeHighlightStyle, { fallback: true }),
          EditorView.domEventHandlers({
            click: (event, v) => {
              const line = (event.target as HTMLElement).closest(".cm-line");
              if (line) cite(v.state.doc.lineAt(v.posAtDOM(line)).number);
            },
          }),
          dynamic.of(dynamicExtensions()),
        ],
      }),
    });
    scrollToHighlight();
    return () => view?.destroy();
  });

  // Re-render when the inputs change after mount.
  $effect(() => {
    void [file, firstLine, highlight]; // dependencies read inside dynamicExtensions()
    if (!view) return;
    const doc = view.state.doc;
    view.dispatch({
      changes: doc.toString() === text ? undefined : { from: 0, to: doc.length, insert: text },
      effects: dynamic.reconfigure(dynamicExtensions()),
    });
    scrollToHighlight();
  });
</script>

<div class="code-view" bind:this={host} data-testid="code-view"></div>

<style>
  .code-view {
    border: 1px solid var(--border);
    border-radius: 0.375rem;
    overflow: hidden;
    background: var(--surface);
  }
  .code-view :global(.cm-editor) { max-height: 32rem; font-family: var(--mono); font-size: 0.85rem; }
  .code-view :global(.cm-editor.cm-focused) { outline: none; }
  .code-view :global(.cm-scroller) { font-family: var(--mono); }
  .code-view :global(.cm-line) { cursor: pointer; }
  .code-view :global(.cm-hl-line) { background: color-mix(in srgb, var(--accent) 18%, transparent); }
  .code-view :global(.cm-gutters) { background: var(--bg); color: var(--muted); border-right: 1px solid var(--border); }
  .code-view :global(.cm-gutterElement) { cursor: pointer; }
</style>
