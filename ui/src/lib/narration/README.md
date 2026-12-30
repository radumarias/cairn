# Narration slot

A slot is a place where an agent's explanation can appear, with the code's own
words as fallback. Import from `ui/src/lib/narration`.

```svelte
<NarrationSlot kind="node" id={node.id}
  fallback={{ signature: node.signature, doc: node.doc, summary: node.summary?.text }}
  oncite={(c) => /* optional: also move the map to c.file:c.line */ } />
```

Props
- `kind`: `node | step | area | path_intro`; `id`: the node, step, area or path id.
- `fallback`: `{ signature?, doc?, summary? }`, shown when there is no narration (no agent, agent failed, or no sentence cited code).
- `level`: overrides the reader level from Settings (`beginner | intermediate | expert`).
- `fallbackView`: a snippet rendered instead of `fallback`, for a host with its own layout (the path player's lesson).
- `generate` (default true): call `POST /api/narration` when nothing is cached ("generate on open"). `false` only reads the cache and offers an "Explain with the agent" button instead (the node panel, where a click on the canvas must not start the agent).
- `oncite(citation)`: fired when a citation is opened.

Behaviour
- Reads `GET /api/narration`, then generates if empty. Shows a loading line, a `stale` badge when the code changed, and the fallback otherwise. Never blocks the screen: errors fall back too.
- A stale narration has a "Write it again" button: `POST /api/narration` for the same slot, which asks the agent again because the cached one no longer matches the code. With no agent the old narration stays, and the slot says so.
- Each citation is a button `file:line`; opening it shows the source around that line in a `CodeView` with the line highlighted (`GET /api/source`).
- Re-runs when `kind`, `id` or the reader level change.

Other exports
- `CitedSentences`: render an existing `Narration`, or a paragraph of a reply (`lib/chat`), where a sentence may cite nothing. Names between backticks are printed as code.
- `readerLevel`: reactive store (`.value`, `.set(level)`), kept in localStorage `cairn.readerLevel`.
- `nodeAt(nodes, file, line)`: the tightest graph node holding a cited line.
