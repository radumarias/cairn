/** What the Flows view works out before it shows anything. */
import type { Codebase, TrailFlow, TrailStep } from "../../lib/atlas/codebase";
import { stepsOf } from "../../lib/atlas/diagrams/flow";
import { plural } from "../../lib/atlas/labels";

/** "What happens when a request arrives?" under the heading "What happens when…" */
export const askOf = (flow: TrailFlow): string => flow.ask.replace(/^What happens when /, "").replace(/^./, (c) => c.toUpperCase());

/** The flows whose title or question has all of these words. */
export function matching(flows: readonly TrailFlow[], text: string): TrailFlow[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  return flows.filter((f) => {
    const name = `${f.title} ${f.ask}`.toLowerCase();
    return words.every((w) => name.includes(w));
  });
}

/** How long a flow is, and where it comes from. */
export function sizeOf(flow: TrailFlow): string {
  const ways = flow.ways.length > 1 ? `, ${flow.ways.length} ways it can go` : "";
  return `${plural(stepsOf(flow, undefined).length, "step")}${ways}${flow.author === "graph" ? ", from the graph" : ""}`;
}

/** Where the flows of a codebase come from, in a sentence. */
export function sourceOf(cb: Codebase): string {
  const read = cb.trail.flows.filter((f) => f.author === "graph").length;
  const told = cb.trail.flows.length - read;
  const alone = read === 1 ? "One flow, read from the calls in the graph." : `${read} flows, read from the calls in the graph.`;
  if (!told) return `${alone} More of them, and the parts they belong to, have to be written.`;
  const also = read ? `, and ${read === 1 ? "one" : read} read from the calls in the graph` : "";
  return `${told === 1 ? "One thing" : `${told} things`} ${cb.name} does, told from start to end${also}.`;
}

/** Who does a step: "Browser to Server", or one name for what somebody does alone. */
export function whoOf(flow: TrailFlow, step: TrailStep): string {
  const title = (id: string) => flow.actors.find((a) => a.id === id)?.title ?? id;
  return step.from === step.to ? title(step.from) : `${title(step.from)} to ${title(step.to)}`;
}

export interface PurposeStep {
  flow: TrailFlow;
  step: TrailStep;
  /** Where it is in the usual way of its flow. */
  at: number;
}
/** The steps that are part of a job, flow by flow. */
export const stepsFor = (cb: Codebase, purpose: string): PurposeStep[] =>
  cb.trail.flows.flatMap((flow) => stepsOf(flow, undefined).flatMap((step, at) => (step.purpose === purpose ? [{ flow, step, at }] : [])));
