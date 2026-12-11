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
- `generate` (default true): call `POST /api/narration` when nothing is cached ("generate on open"). `false` only reads the cache.
- `oncite(citation)`: fired when a citation is opened.

Behaviour
- Reads `GET /api/narration`, then generates if empty. Shows a loading line, a `stale` badge when the code changed, and the fallback otherwise. Never blocks the screen: errors fall back too.
- Each citation is a button `file:line`; opening it shows the source around that line in a `CodeView` with the line highlighted (`GET /api/source`).
- Re-runs when `kind`, `id` or the reader level change.

Other exports
- `CitedSentences`: render an existing `Narration` (used by Ask).
- `readerLevel`: reactive store (`.value`, `.set(level)`), kept in localStorage `cairn.readerLevel`.
- `nodeAt(nodes, file, line)`: the tightest graph node holding a cited line.
