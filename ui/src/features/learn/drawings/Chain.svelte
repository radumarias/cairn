<script lang="ts">
  import { sureText } from "../../../lib/atlas/labels";
  import Seg from "../../../lib/atlas/ui/Seg.svelte";
  import { holds, linksOf, turned, weakest, type Sure } from "./chain";
  import type { ChainData, ChainLine } from "./data";
  import Head from "./Head.svelte";
  import type { DrawingProps } from ".";

  /** Calls, one after the other, with how sure each is. A click on a link shows what a less sure one would do to the chain. */
  let { cb, drawing, onshow }: DrawingProps = $props();
  const d = $derived(drawing.data as ChainData);
  const chains = $derived<ChainLine[]>(d.chains ?? [{ label: "", title: d.title ?? "", nodes: d.nodes! }]);

  let picked = $state(0);
  const nodes = $derived(chains[picked]!.nodes);
  const real = $derived(linksOf(cb, nodes));
  /** What the reader made of the links, by chain and link. */
  let own = $state.raw<Record<string, Sure>>({});
  const links = $derived(real.map((l, i) => own[`${picked} ${i}`] ?? l));
  const weak = $derived(weakest(links));
  const worst = $derived(links[weak]);
  const good = $derived(links.every(holds));
  const changed = $derived(links.some((l, i) => l !== real[i]));

  const said = (l: Sure) => sureText(l.sure, l.score) ?? "read from the code";
</script>

<Head title={d.title ?? "A chain is as sure as its weakest link"} text={d.text ?? "These are real calls. Click a link to change how sure it is."}>
  {#if chains.length > 1}
    <Seg small label="Chain" value={String(picked)} options={chains.map((c, i) => ({ value: String(i), title: c.label, tip: c.title }))} onchange={(v) => (picked = Number(v))} />
  {/if}
</Head>
<ol class="links2">
  {#each nodes as n, i (`${picked} ${i}`)}
    {@const l = links[i]}
    <li>
      {#if n}<button type="button" class="cnode" onclick={() => onshow(n)}><code>{cb.label(n)}</code><span>{cb.file(n.file)?.tile ?? n.file}</span></button>{:else}<span class="cnode"><code>?</code><span>no longer in the code</span></span>{/if}
      {#if l}
        <button
          type="button"
          class="clink s{l.sure}"
          class:low={l.sure === 1 && !holds(l)}
          class:weak={i === weak && l.sure > 0}
          onclick={() => (own = { ...own, [`${picked} ${i}`]: turned(l) })}
          aria-label="Link {i + 1}: {said(l)}. Click to change it."><i></i><em>{said(l)}</em>{#if i === weak && l.sure > 0}<strong>weakest link</strong>{/if}</button
        >
      {/if}
    </li>
  {/each}
</ol>
{#if worst}
  <div class="verdict {good ? 'good' : 'bad'}">
    <p>
      <strong>{worst.sure === 0 ? "Every link was read from the code." : `The chain is ${said(worst)}.`}</strong>
      {good ? "Each link on its own could back a question." : "A question may not rest on that link: a worked out call needs 0.80 or more."}
    </p>
    {#if changed}<button type="button" class="link" onclick={() => (own = {})}>As it is in the code</button>{/if}
  </div>
{/if}
