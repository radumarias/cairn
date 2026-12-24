import type { Component } from "svelte";
import Ask from "../features/ask/Route.svelte";
import Atlas from "../features/atlas/Route.svelte";
import Change from "../features/change/Route.svelte";
import Flows from "../features/flows/Route.svelte";
import Learn from "../features/learn/Route.svelte";
import MapView from "../features/map/Route.svelte";
import NodeView from "../features/node/Route.svelte";
import Paths from "../features/paths/Route.svelte";
import Progress from "../features/progress/Route.svelte";
import Settings from "../features/settings/Route.svelte";
import Start from "../features/start/Route.svelte";
import Trace from "../features/trace/Route.svelte";

/** Route id to its view. Feature tasks replace the component in their own folder. */
export const views: Record<string, Component> = {
  learn: Learn,
  atlas: Atlas,
  flows: Flows,
  start: Start,
  map: MapView,
  paths: Paths,
  trace: Trace,
  ask: Ask,
  change: Change,
  progress: Progress,
  settings: Settings,
  node: NodeView,
};
