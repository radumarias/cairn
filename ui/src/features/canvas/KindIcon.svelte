<script lang="ts">
  // A 12 px glyph for a card's kind, drawn for Cairn.
  let { kind, level }: { kind: string; level: string } = $props();

  const shape = $derived(
    level === "area"
      ? "area"
      : level === "package"
        ? "package"
        : level === "module"
          ? "module"
          : level === "file"
            ? "file"
            : /^(function|method|fn|constructor)$/.test(kind)
              ? "function"
              : /^(struct|class|enum|variant|type|interface|trait|impl|union)$/.test(kind)
                ? "type"
                : "symbol",
  );
</script>

<svg class="icon" viewBox="0 0 16 16" aria-hidden="true" data-shape={shape}>
  {#if shape === "area"}
    <path d="M8 2.5l5.5 3-5.5 3-5.5-3z" /><path d="M2.5 8.5l5.5 3 5.5-3" /><path d="M2.5 11.2l5.5 3 5.5-3" />
  {:else if shape === "package"}
    <path d="M2.5 5l5.5-2.5L13.5 5v6L8 13.5 2.5 11z" /><path d="M2.5 5L8 7.5 13.5 5M8 7.5v6" />
  {:else if shape === "module"}
    <path d="M2 4.5c0-.6.4-1 1-1h3l1.5 1.5H13c.6 0 1 .4 1 1V12c0 .6-.4 1-1 1H3c-.6 0-1-.4-1-1z" />
  {:else if shape === "file"}
    <path d="M4 2h5l3 3v9H4z" /><path d="M9 2v3h3" />
  {:else if shape === "function"}
    <path d="M10.5 2.5c-2 0-2.5 1-2.8 3L6.8 11c-.3 1.8-.8 2.5-2.3 2.5" /><path d="M5 6.5h5.5" />
  {:else if shape === "type"}
    <path d="M6 2.5c-1.5 0-2 .5-2 2v1.8c0 .8-.5 1.2-1.5 1.7 1 .5 1.5.9 1.5 1.7v1.8c0 1.5.5 2 2 2" /><path d="M10 2.5c1.5 0 2 .5 2 2v1.8c0 .8.5 1.2 1.5 1.7-1 .5-1.5.9-1.5 1.7v1.8c0 1.5-.5 2-2 2" />
  {:else}
    <path d="M8 2.5l5.5 5.5L8 13.5 2.5 8z" />
  {/if}
</svg>

<style>
  .icon {
    width: 12px;
    height: 12px;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
