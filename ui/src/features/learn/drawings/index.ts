/** The drawings that a chapter or a stop can bring along, by their kind. */
import type { Component } from "svelte";
import type { Schemas } from "../../../api/client";
import type { Chapter, Codebase, Place } from "../../../lib/atlas/codebase";
import Bars from "./bars/Bars.svelte";
import Chain from "./Chain.svelte";
import Disk from "./Disk.svelte";
import Fields from "./Fields.svelte";
import Forms from "./forms/Forms.svelte";
import Guard from "./Guard.svelte";
import Life from "./Life.svelte";
import Plug from "./Plug.svelte";
import Ring from "./Ring.svelte";
import Sets from "./Sets.svelte";
import Tables from "./Tables.svelte";
import Two from "./Two.svelte";

export interface DrawingProps {
  cb: Codebase;
  chapter: Chapter;
  /** The stop's own drawing; on the page of a chapter, the one its stops share. */
  drawing: Schemas["Drawing"];
  onshow: (place: Place) => void;
  /** Drawn on the page of a chapter: the whole of it, in no particular state. */
  sheet?: boolean;
}

const KINDS: Record<string, Component<DrawingProps>> = {
  bars: Bars,
  chain: Chain,
  disk: Disk,
  fields: Fields,
  forms: Forms,
  guard: Guard,
  life: Life,
  play: Two,
  plug: Plug,
  ring: Ring,
  sets: Sets,
  tables: Tables,
};

/** `undefined` for a kind that this page cannot draw. The lesson shows the code instead. */
export const drawingOf = (kind: string | undefined): Component<DrawingProps> | undefined => (kind !== undefined && Object.hasOwn(KINDS, kind) ? KINDS[kind] : undefined);
