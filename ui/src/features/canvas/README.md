# Card canvas

The default view of the workspace (`#/explore`, "Explore"): the codebase as cards
and labelled containers, one level at a time, drawn with Svelte Flow
(`@xyflow/svelte`, MIT) and laid out with dagre (`@dagrejs/dagre`, MIT).

## Levels

The canvas follows the workspace breadcrumb. The deepest step that is not a
symbol is the level on screen:

| breadcrumb ends at | on screen |
| --- | --- |
| system (a system of repositories) | one container per repository holding its areas, and the links between repositories, marked as crossing |
| repository | the areas (of that repository, in a system); an area of two or more parts is a container of its parts |
| area | its parts; a part with children is a container of them |
| package, module | its children; sub-modules are containers of their files |
| file | its symbols; a symbol with members (a struct and its methods) is a container |

At symbol granularity (`workspace.granularity === "symbols"`) files are containers
of their symbols too. A step with nothing inside (a file with no symbols) shows
the level it sits in, with that card selected.

Clicking a card with children drills into it (`workspace.drill`); a leaf is
selected and opens in the Info tab. A card inside a container drills through the
container. A step with a node is a selection and uses the shell's `#/node?id=`;
a step without one (an area, a directory) is kept as `#/explore?in=<id>` (`url.ts`,
also the view's `crumbHref`), so Back, Forward, reload, Esc and the breadcrumb come
back to it. On such a fragment the canvas moves the breadcrumb to that step, or
rebuilds it from the graph (`CanvasData.trailTo`) when it is not on the breadcrumb.

At most 60 cards are on a screen (`MAX_CARDS`): the most connected items are kept
and the rest fold into a `+N more` card; what is left of the budget is shared out
among the containers, each folding into its own `+N more`. Clicking `+N more`
unfolds that level or container; "Fold" in the level header folds it back.

In a system (`RepoSummary.repos` is not empty) the breadcrumb reads system, repository,
area, and on down. An edge whose ends are in different repositories is `crossing`
(accent colour, "across repositories" in its label); an edge made only of `same_type_as`
is an `association` and has no arrow. `lib/workspace` has the helpers that say which
repository an item, an area or a file is in (`repoOf*`).

## Layout

`layout.ts` is a pure function of the boxes and edges, so the same level always
gets the same positions (tested). Card sizes are fixed (`CARD`, `CHIP`), so nothing
is measured in the DOM. Connected boxes are laid out by dagre, left to right or top
to bottom, a long flow wrapped into bands, whichever shows the cards largest; loose
boxes are packed around them (skyline packing). Inside a container the cards sit
in a grid in the order of the flow. Above 200 cards (`WORKER_THRESHOLD`) the layout
runs in a module worker (`layout.worker.ts`); below that inline.

Zoomed out, cards show fewer and larger words (`.far`, `.farther` on the canvas).
The minimap appears once the reader zooms or pans away from the fitted view.

## Hooks for later tasks

- **Category filter, granularity**: the canvas reads `workspace.hidden` and
  `workspace.granularity`. A control that changes them is all a filter needs;
  a card is hidden when everything it holds is in a hidden category.
- **Overlays** (learning path, diff, tour): `addCanvasOverlay({ id, card?, edge? })`
  from `hooks.svelte.ts` returns a remover. `card(card)` and `edge(edge)` return a
  mark `{ tone?: "accent" | "warn" | "danger" | "muted", badge?: string, dim?: boolean }`
  or nothing. Marks are redrawn when the overlay list or the overlay's own reactive
  state changes; the layout is kept. Cards carry `node` (graph node id) and `id`
  (hierarchy or area id) to match on.
- **Tools that take clicks** (Path): `setCanvasPicker(card => boolean)` from `hooks.svelte.ts`;
  return true when the click was used, and the canvas does not open the card.
- **Tour focus**: `focusCanvas(ids)` rings the cards (by card id or node id) and fits
  the view to them; `focusCanvas(null)` clears it. To move the canvas to another
  level first, change the breadcrumb (`workspace.drill` / `jump`), or link to
  `#/node?id=<node>` or `#/explore?in=<item or area id>`.

## Files

| file | what |
| --- | --- |
| `Route.svelte` | the view registered in `src/app/views.ts` |
| `Flow.svelte` | loading, folding, layout, nodes and edges, fit, hover |
| `CardFace.svelte`, `CardNode.svelte`, `GroupNode.svelte`, `LinkEdge.svelte` | cards, containers, edges |
| `model.ts` | cards, edges rolled up per direction, folding (pure) |
| `data.ts` | reads a level from the API (`getRepo`, `getHierarchy`) |
| `layout.ts`, `run-layout.ts`, `layout.worker.ts` | the layout, and where it runs |
| `hooks.svelte.ts` | overlays and tour focus |
| `url.ts` | the canvas's place in the fragment (`#/explore?in=`) |
