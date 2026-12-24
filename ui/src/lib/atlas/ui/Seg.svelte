<script lang="ts" generics="V extends string">
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";

  /** A row of choices, one of them chosen. */
  interface Option {
    value: V;
    title: string;
    icon?: IconName;
    off?: boolean;
    tip?: string;
  }
  interface Props {
    value: V;
    options: readonly Option[];
    onchange: (v: V) => void;
    label: string;
    small?: boolean;
  }
  let { value, options, onchange, label, small = false }: Props = $props();
</script>

<div class="seg" class:small role="group" aria-label={label}>
  {#each options as o (o.value)}
    <button type="button" class:on={o.value === value} aria-pressed={o.value === value} disabled={o.off} title={o.tip} onclick={() => onchange(o.value)}
      >{#if o.icon}<Icon n={o.icon} />{/if}<span>{o.title}</span></button
    >
  {/each}
</div>
