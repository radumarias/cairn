<script lang="ts">
  import type { Schemas } from "../../api/client";
  import { ChatLog, type Answer } from "../../lib/chat";
  import { focusCanvas } from "../canvas/hooks.svelte";
  import { nodeAt } from "../../lib/narration";
  import { useWorkspace, nodeHash } from "../../lib/workspace";
  import Settings from "../settings/Settings.svelte";
  import { where } from "../trace/where";
  import { conversation as chat } from "./conversation";

  // The shell provides the workspace; the view still works on its own without it.
  let ws: ReturnType<typeof useWorkspace> | null = null;
  try {
    ws = useWorkspace();
  } catch {
    ws = null;
  }

  let question = $state("");
  let showSettings = $state(false);
  let log = $state<ReturnType<typeof ChatLog>>();

  /** The selection the reader does not want to ask about, until they select something else. */
  let dropped = $state<string | null>(null);
  $effect(() => {
    if (ws?.selection !== dropped) dropped = null;
  });
  const open = $derived.by(() => {
    const id = ws?.selection ?? null;
    if (id === null || id === dropped) return null;
    const last = ws?.trail.at(-1);
    return { id, label: last?.node === id ? last.label : "the selected code" };
  });

  async function send() {
    if (!question.trim() || chat.busy) return;
    const asked = question;
    const reply = chat.ask(asked, { about: open ? [open.id] : [] });
    question = "";
    void log?.showLast();
    // What could not be sent is back in the box, unless the reader is writing something else.
    if ((await reply) && !question) question = asked;
    void log?.showLast();
  }

  function onkeydown(e: KeyboardEvent) {
    // Enter also ends a word that is being composed (Japanese, Chinese). Safari tells so only by the code 229.
    if (e.key !== "Enter" || e.shiftKey || e.isComposing || e.keyCode === 229) return;
    e.preventDefault();
    void send();
  }

  /** A citation opened: select the node that holds that line and bring it into view. */
  function onCite(c: Schemas["Citation"], answer: Answer) {
    const node = nodeAt(answer.subgraph.nodes, c.file, c.line);
    if (!node || !ws) return;
    ws.select(node.id);
    focusCanvas([node.id]);
  }
</script>

<section class="ask">
  <div class="head">
    <h2>Ask</h2>
    <button type="button" class="gear" aria-label="Settings" aria-expanded={showSettings} onclick={() => (showSettings = !showSettings)}>⚙</button>
    {#if chat.turns.length}<button type="button" class="ghost new" onclick={() => chat.clear()}>New conversation</button>{/if}
  </div>
  {#if showSettings}<Settings />{/if}

  <ChatLog bind:this={log} {chat} oncite={onCite}>
    {#snippet more(answer)}
      {@const nodes = answer.subgraph.nodes}
      {#if nodes.length}
        <!-- With no agent the matches are most of the answer, so they are open. -->
        <details open={answer.reply.author === "cairn"}>
          <summary>Code this reply looked at ({nodes.length})</summary>
          <button type="button" class="link" onclick={() => focusCanvas(nodes.map((n) => n.id))}>Show on the map</button>
          <ul>
            {#each nodes as n (n.id)}
              <li><a href={nodeHash(n.id)}>{n.label}</a> <span class="muted">{n.file ? where(n) : ""}</span></li>
            {/each}
          </ul>
        </details>
      {/if}
    {/snippet}
  </ChatLog>

  <form onsubmit={(e) => { e.preventDefault(); void send(); }}>
    <label for="ask-q">Ask about this repository</label>
    {#if open}
      <p class="about">
        About <code>{open.label}</code>
        <button type="button" class="drop" aria-label="Do not ask about {open.label}" onclick={() => (dropped = open.id)}>×</button>
      </p>
    {/if}
    <textarea id="ask-q" rows="2" bind:value={question} {onkeydown} placeholder={chat.turns.length ? "Ask a follow-up" : "Where does a put request end up?"}></textarea>
    <div class="send">
      <span class="muted">Enter sends, Shift+Enter starts a new line.</span>
      <!-- Ask keeps its place: a second click on it must not land on Stop. -->
      {#if chat.busy}<button type="button" class="stop" onclick={() => chat.stop()}>Stop</button>{/if}
      <button type="submit" class="primary" disabled={!question.trim() || chat.busy}>Ask</button>
    </div>
  </form>
</section>

<style>
  .ask { --below-chat: 200px; }
  .head { display: flex; align-items: center; gap: var(--space-2, 8px); margin-bottom: var(--space-4, 16px); }
  .head h2 { margin: 0; }
  .gear { background: transparent; border: 0; cursor: pointer; font-size: 1.1em; color: inherit; }
  .new { margin-left: auto; }
  form { display: grid; gap: var(--space-2, 8px); margin: var(--space-5, 24px) 0 0; }
  textarea { font: inherit; resize: vertical; }
  .about { display: flex; align-items: center; gap: 6px; margin: 0; color: var(--muted, inherit); font-size: var(--text-sm, 0.9em); }
  .drop { padding: 0 6px; background: transparent; border: 0; color: inherit; cursor: pointer; }
  .send { display: flex; justify-content: space-between; align-items: center; gap: var(--space-2, 8px); font-size: var(--text-sm, 0.9em); }
  .stop { margin-left: auto; }
  details { margin-top: var(--space-2, 8px); }
  summary { cursor: pointer; color: var(--muted, inherit); }
  .link { background: none; border: 0; padding: 4px 0; color: var(--accent, inherit); cursor: pointer; font: inherit; text-decoration: underline; }
</style>
