import type { Component } from "svelte";
import type { Crumb } from "./model";
import type { Workspace } from "./store.svelte";

/** What the shell passes to the view in the canvas. */
export interface CanvasProps {
  /** The shared state: read `selection`, `trail`, `scope`, `granularity`, `hidden`, `tool`; call `select`, `drill`, `up`. */
  workspace: Workspace;
}

/**
 * A view that fills the canvas, the large area in the middle of the workspace.
 * The shell lists them in `ui/src/app/views.ts`; the toolbar switches between
 * them and `#/<id>` opens one.
 *
 * The component fills its host (`height: 100%`); it scrolls itself when it needs to.
 * It may handle Escape itself (the map goes up a frame): it calls
 * `preventDefault()` and the shell then leaves the breadcrumb alone.
 */
export interface CanvasView {
  /** Also the fragment path: `#/<id>`. */
  id: string;
  /** The toolbar label. */
  label: string;
  /** A component that accepts `CanvasProps`; views that need no workspace may ignore them. */
  component: Component<CanvasProps>;
  /** Shown as a toolbar tab; others sit in the "More" menu. */
  primary: boolean;
  /**
   * Where a breadcrumb step leads while this view is on screen, for views that
   * keep their own place in the fragment (the map: `#/map?item=<id>`). Null or
   * absent: a step with a node opens that node (`#/node?id=`), any other step only
   * changes the breadcrumb.
   */
  crumbHref?: (crumb: Crumb) => string | null;
  /** The fragment the toolbar tab links to, given the selection (the map opens at it) and whether the view is open now. */
  href?: (selection: string | null, open: boolean) => string;
  /**
   * The view is about the whole repository (the Domain view): the canvas's
   * trail, scope and selection do not apply to it, so the breadcrumb stops at
   * the repository, Esc does not walk the hidden trail, and Info shows no
   * scope and only a node opened while the view is open.
   */
  wholeRepo?: boolean;
  /**
   * The view fills the window and brings its own panels, filters and keys (Learn,
   * Explore, Flows): the shell shows no filter bar, breadcrumb or side panel, and
   * a link to a node opens in the card canvas instead.
   */
  wide?: boolean;
}
