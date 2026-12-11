<script lang="ts">
  // The files saved under `.cairn/team/`, side by side. Everything from a file is shown as text.
  import { noteOnly } from "../paths/playerState.svelte";
  import {
    columns,
    memberStates,
    problemsText,
    stateText,
    tally,
    tallyText,
    teamHref,
    type MemberState,
    type TeamData,
  } from "./team";

  interface Props {
    data: TeamData;
    /** The path whose steps are shown against the members. */
    plan: string | null;
  }
  let { data, plan }: Props = $props();

  const cols = $derived(columns(data.paths));
  const members = $derived(data.team.members.map((m) => ({ m, states: memberStates(m) })));
  const chosen = $derived(cols.find((c) => c.id === plan) ?? null);
  const empty = $derived(data.team.members.length === 0 && data.team.unreadable.length === 0);
  const cellState = (states: Map<string, MemberState>, step: string): MemberState => states.get(step) ?? "unread";
</script>

<h3>Team</h3>

{#if data.team.message}
  <p class="notice" role="alert">{data.team.message}</p>
{/if}
{#if data.team.not_read > 0}
  <p class="notice" role="alert">
    {data.team.not_read} {data.team.not_read === 1 ? "file was" : "files were"} left out: only the first 200 files are read.
  </p>
{/if}

{#if empty && !data.team.message}
  <p>
    Save the progress files your team sends you in <code>.cairn/team/</code> in this repository.
    Cairn keeps that folder out of git, so the files are not committed.
  </p>
{/if}

{#if members.length > 0}
  <p class="muted">
    Compared with the code in this checkout. "Changed since" means the code is not what it was when the person
    read the step; a person on another branch shows more.
  </p>
  <div class="scroll">
    <table class="team">
      <thead>
        <tr>
          <th scope="col">Member</th>
          {#each cols as c (c.id)}
            <th scope="col">
              <a href={teamHref(c.id)} aria-current={chosen?.id === c.id ? "true" : undefined}>{c.title}</a>
              {#if c.kind === "plan"}<span class="muted problems">{problemsText(c.problems.length)}</span>{/if}
            </th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#each members as { m, states }, i (i)}
          <tr>
            <th scope="row">
              <span class="who">{m.learner || "(no name)"}</span>
              <span class="muted">{m.file}, {m.exported_on}</span>
              {#if m.unknown > 0}
                <span class="muted">{m.unknown} {m.unknown === 1 ? "record is" : "records are"} for steps not in this checkout</span>
              {/if}
            </th>
            {#each cols as c (c.id)}
              <td>{tallyText(tally(c, states))}</td>
            {/each}
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

{#if data.team.unreadable.length > 0}
  <h4>Files that were not read</h4>
  <ul class="unreadable">
    {#each data.team.unreadable as u, i (i)}
      <li><code>{u.file}</code>: {u.message}</li>
    {/each}
  </ul>
{/if}

{#if chosen && members.length > 0}
  <h4>{chosen.title}</h4>
  {#if chosen.problems.length > 0}
    <ul class="problems-list">
      {#each chosen.problems as p, i (i)}
        <li>{p.message}</li>
      {/each}
    </ul>
  {/if}
  <div class="scroll">
    <table class="team steps">
      <thead>
        <tr>
          <th scope="col">Step</th>
          {#each members as { m }, i (i)}
            <th scope="col">{m.learner || "(no name)"}</th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#each chosen.steps as s, n (n)}
          <tr>
            <th scope="row">{noteOnly(s) ? "" : `${n + 1}. `}{s.title}</th>
            {#each members as { states }, i (i)}
              {@const st = cellState(states, s.id)}
              <td data-state={st}>{stateText[st]}</td>
            {/each}
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{:else if members.length > 0}
  <p class="muted">Choose a plan or a path in the heading of the table to see its steps against the members.</p>
{/if}

<style>
  h3, h4 { margin: 0; }
  p { margin: 0; }
  .notice { padding: var(--space-2) var(--space-3); border-radius: var(--radius); background: var(--warn-soft); }
  .scroll { overflow-x: auto; }
  table { border-collapse: collapse; width: 100%; }
  th, td { text-align: left; padding: var(--space-2) var(--space-3); border-bottom: 1px solid var(--border); vertical-align: top; }
  thead th { white-space: nowrap; }
  .who, .problems { display: block; }
  .who { font-weight: 600; }
  th .muted { font-weight: 400; font-size: var(--text-sm); display: block; }
  td[data-state="stale"] { color: var(--warn); }
  td[data-state="unread"] { color: var(--muted); }
  td[data-state="failed"] { color: var(--danger); }
  ul { margin: 0; padding-left: var(--space-4); }
</style>
