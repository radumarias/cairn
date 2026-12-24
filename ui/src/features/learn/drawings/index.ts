/** The drawings that a chapter or a stop can bring along, by their kind. */
import type { Component } from "svelte";
import type { Schemas } from "../../../api/client";
import type { Chapter, Codebase, Place } from "../../../lib/atlas/codebase";

export interface DrawingProps {
  cb: Codebase;
  chapter: Chapter;
  /** The stop's own drawing; on the page of a chapter, the one its stops share. */
  drawing: Schemas["Drawing"];
  onshow: (place: Place) => void;
  /** Drawn on the page of a chapter: the whole of it, in no particular state. */
  sheet?: boolean;
}

const KINDS: Record<string, Component<DrawingProps>> = {};

/** `undefined` for a kind that this page cannot draw. The lesson shows the code instead. */
export const drawingOf = (kind: string | undefined): Component<DrawingProps> | undefined => (kind !== undefined && Object.hasOwn(KINDS, kind) ? KINDS[kind] : undefined);
