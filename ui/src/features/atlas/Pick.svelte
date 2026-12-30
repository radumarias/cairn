<script lang="ts">
  import type { Codebase } from "../../lib/atlas/codebase";
  import Dot from "../../lib/atlas/ui/Dot.svelte";
  import FileName from "../../lib/atlas/ui/FileName.svelte";
  import { matching } from "./atlas";

  /** A field that suggests files. */
  let { cb, label, value, onpick }: { cb: Codebase; label: string; value: number | null; onpick: (file: number) => void } = $props();

  const id = $props.id();
  /** What was typed. `null`: the field only shows the file. */
  let text = $state<string | null>(null);
  let at = $state(0);
  const list = $derived(text === null ? [] : matching(cb.files, text, 7));
  const open = $derived(list.length > 0);

  function take(i: number) {
    text = null;
    onpick(i);
  }
  function onkeydown(e: KeyboardEvent & { currentTarget: HTMLInputElement }) {
    const chosen = list[at];
    if (e.key === "ArrowDown") at = Math.min(list.length - 1, at + 1);
    else if (e.key === "ArrowUp") at = Math.max(0, at - 1);
    else if (e.key === "Enter" && chosen) {
      take(chosen.i);
      e.currentTarget.blur();
    } else if (e.key === "Escape") {
      // It closes the suggestions, not what lies behind them.
      e.stopPropagation();
      e.currentTarget.blur();
    } else return;
    e.preventDefault();
  }
</script>

<div class="pick">
  <label
    ><span>{label}</span><input
      type="text"
      role="combobox"
      autocomplete="off"
      spellcheck="false"
      aria-expanded={open}
      aria-controls="{id}-list"
      aria-autocomplete="list"
      aria-activedescendant={open ? `${id}-${at}` : undefined}
      placeholder="Type a file name"
      value={text ?? (value === null ? "" : cb.files[value]!.short)}
      onfocus={() => {
        text = "";
        at = 0;
      }}
      onblur={() => (text = null)}
      oninput={(e) => {
        text = e.currentTarget.value;
        at = 0;
      }}
      {onkeydown}
    /></label
  >
  {#if open}
    <ul role="listbox" id="{id}-list" aria-label={label}>
      {#each list as f, i (f.i)}
        <!-- The field keeps the focus: its keys choose a row, and a press must not take it away. -->
        <li
          role="option"
          id="{id}-{i}"
          aria-selected={i === at}
          class:on={i === at}
          onpointerdown={(e) => {
            e.preventDefault();
            take(f.i);
            if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
          }}
        >
          <Dot category={f.category} /><FileName {f} />
        </li>
      {/each}
    </ul>
  {/if}
</div>
