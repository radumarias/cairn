# Map

The explorable map with semantic zoom. One frame (a container and its children)
is drawn at a time: areas, then modules, files, symbols.

| File | What |
| --- | --- |
| `model.ts` | Frames, edge aggregation, the nine-area bound, deterministic layout |
| `data.ts` | `MapData`: loads frames, knows each item's parent, resolves deep links |
| `style.ts` | Base style, overlays, selection; the `Overlay` type and `defineOverlay` |
| `overlay-registry.ts` | Finds every file in `overlays/` |
| `renderer.ts`, `sigma-renderer.ts` | The drawing seam and its Sigma.js implementation |
| `url.ts` | The map's place in the fragment; `mapHref(nodeId)` for links from other views |
| `testing/synthetic.ts` | A synthetic repository of about 1,600 nodes for tests |

## A system

When `getRepo` lists `repos`, the top frame has one node per repository (kind `repo`) and the
links between them, marked `crossing`; a repository opens into its own areas, folded to nine
on their own (`map:other-areas:<name>`), so areas of different repositories never share a node.
Items carry `repo` (name and order), which the `repository` overlay colours by; that overlay
is `systemOnly` and is offered only in a system.

## Linking to the map

`#/map?node=<NodeId>` opens the frame that holds the node and selects it. The map
writes `#/map?in=<frame>&node=<NodeId>` (or `&item=<id>` for an item with no
graph node). Use `mapHref(nodeId)` rather than building the string.

## Adding an overlay

Add one file under `overlays/`; nothing else changes:

```ts
import { defineOverlay } from "../style";

export default defineOverlay({
  id: "progress",
  label: "Progress",
  description: "Shades what you have already read.",
  legend: [{ label: "Read", color: "#16a34a" }],
  async prepare(frame) {
    // load what the hooks need for this frame
  },
  node: (item, base) => (/* read? */ false ? { opacity: 0.4 } : {}),
  edge: (edge, base) => ({}),
});
```

`node` and `edge` return changes on top of the style so far; active overlays
apply in file-name order. Give colours as `#rgb` or `#rrggbb`: opacity is folded
into the colour, which only works for hex. `prepare` runs once per frame before
the overlay styles it; if it throws, the overlay is turned off and the reader
sees why.
