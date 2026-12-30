<script lang="ts">
  import type { Codebase, Place, Stop } from "../../lib/atlas/codebase";
  import { sureOf, sureText } from "../../lib/atlas/labels";
  import { progress } from "../../lib/atlas/progress.svelte";
  import type { IconName } from "../../lib/atlas/ui/icons";
  import Icon from "../../lib/atlas/ui/Icon.svelte";
  import Prose from "../../lib/atlas/ui/Prose.svelte";
  import { viewKeyBlocked } from "../shortcuts/shortcuts";
  import { askAgain, check, choose, placeFor, placeNext, quizOf, reveal, shuffled, start } from "./quiz";

  /** The question of a stop, under its lesson. */
  let { cb, stop, onshow }: { cb: Codebase; stop: Stop; onshow: (place: Place) => void } = $props();

  const q = $derived(stop.question!);
  const z = $derived(quizOf(stop.id));
  const several = $derived(q.kind === "choose" && q.answers.length > 1);
  const place = $derived(placeFor(q));
  const order = $derived(q.kind === "order" ? shuffled(q.options.length) : []);
  const wrong = $derived(z.wrong !== null);
  const badOption = (i: number) => wrong && z.chosen.includes(i) && !(several && q.answers.includes(i));

  function onkeydown(e: KeyboardEvent) {
    if (viewKeyBlocked(e) || (q.kind !== "choose" && q.kind !== "order")) return;
    const n = Number(e.key);
    if (n >= 1 && n <= q.options.length) {
      e.preventDefault();
      if (q.kind === "choose") choose(stop, n - 1);
      else placeNext(stop, order[n - 1]!);
    } else if (e.key === "Enter" && several && !z.done && z.chosen.length && !wrong && !(e.target instanceof HTMLButtonElement)) {
      e.preventDefault();
      check(stop, z.chosen);
    }
  }
</script>

<svelte:window {onkeydown} />

{#snippet mark(good: boolean, bad: boolean, text: string | number)}{#if good}<Icon n="check" s={13} />{:else if bad}<Icon n="close" s={13} />{:else}{text}{/if}{/snippet}

<section class="quiz" class:shown={z.done && z.shown} class:good={z.done && !z.shown} class:bad={!z.done && wrong} id="question" aria-label="Question">
  <h2>
    <Icon n={z.done && !z.shown ? "check" : "help"} />{z.done ? (z.shown ? "Here is the answer" : "Correct") : progress.again(stop.id) && !z.missed ? "One to see again" : "Check yourself"}
  </h2>
  <p class="qtext"><Prose text={q.text} /></p>

  {#if q.kind === "choose"}
    <div class="opts" role="group" aria-label="Answers">
      {#each q.options as o, i (i)}
        {@const good = z.done && q.answers.includes(i)}
        {@const bad = badOption(i)}
        <button type="button" class="opt" class:on={z.chosen.includes(i)} class:right={good} class:wrong={bad} aria-pressed={z.chosen.includes(i)} disabled={z.done} onclick={() => choose(stop, i)}
          ><kbd>{@render mark(good, bad, i + 1)}</kbd><span><Prose text={o} /></span></button
        >
      {/each}
    </div>
    {#if several && !z.done}<button type="button" class="btn" disabled={!z.chosen.length || wrong} onclick={() => check(stop, z.chosen)}>Check answer</button>{/if}
  {:else if q.kind === "order"}
    <div class="opts" role="group" aria-label="Steps to put in order">
      {#each order as i (i)}
        {@const at = z.chosen.indexOf(i)}
        <button type="button" class="opt" class:on={at >= 0} class:right={z.done} class:wrong={z.wrong === i} disabled={z.done || at >= 0} onclick={() => placeNext(stop, i)}
          ><kbd class:num={at >= 0 || z.done}>{@render mark(false, z.wrong === i, z.done ? i + 1 : at >= 0 ? at + 1 : "")}</kbd><span><Prose text={q.options[i]!} /></span></button
        >
      {/each}
    </div>
    {#if !z.done}<p class="small">{z.chosen.length ? `${z.chosen.length} of ${q.options.length} placed. What comes next?` : "Click the first one, then the next."}</p>{/if}
  {/if}

  {#if place && !z.done}
    {#if z.picking}
      <p class="small">Waiting for your click {place.where}.</p>
    {:else}
      <button type="button" class="btn" onclick={() => start(stop)}><Icon n={place.view satisfies IconName} />Answer {place.where}</button>
    {/if}
  {/if}

  <div aria-live="polite">
    {#if !z.done && z.missed > 0}
      <div class="miss">
        <p>
          <strong>Not quite.</strong>
          {#if wrong && q.kind === "order"}Something comes before that one.{:else if q.hint}<Prose text={q.hint} />{:else if several}Some of these are right and some are not, or one is missing.{:else}Look once more, then try another.{/if}
        </p>
        <button type="button" class="link" onclick={() => reveal(stop)}>Show the answer</button>
      </div>
    {/if}
    {#if z.done}
      <div class="why">
        <p><Prose text={q.why} /></p>
        {#if q.proof.length}
          <ul class="ev">
            {#each q.proof as p, i (i)}
              {@const sure = sureText(sureOf(p.confidence), p.score)}
              <li>
                <button type="button" onclick={() => onshow(p)}><code>{cb.spot(p)}</code><span>{#if p.note}<Prose text={p.note} />{/if}{#if sure}<em>{sure}</em>{/if}</span></button>
              </li>
            {/each}
          </ul>
        {/if}
        <button type="button" class="link" onclick={() => askAgain(stop.id)}><Icon n="again" s={14} />Ask me again</button>
      </div>
    {/if}
  </div>
</section>
