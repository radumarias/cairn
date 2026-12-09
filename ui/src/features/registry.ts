import type { Component } from "svelte";
import Ask from "./ask/Route.svelte";
import Change from "./change/Route.svelte";
import MapView from "./map/Route.svelte";
import Paths from "./paths/Route.svelte";
import Progress from "./progress/Route.svelte";
import Start from "./start/Route.svelte";
import Trace from "./trace/Route.svelte";

/** Route id to its view. Feature tasks replace the component in their own folder. */
export const views: Record<string, Component> = {
  start: Start,
  map: MapView,
  paths: Paths,
  trace: Trace,
  ask: Ask,
  change: Change,
  progress: Progress,
};
