// The team view's numbers: pure functions over `getTeam` and the path list.
import { get, type Schemas } from "../../api/client";
import type { PathList } from "./model";

export type TeamView = Schemas["TeamView"];
export type TeamMember = Schemas["TeamMember"];
export type PathRow = PathList["paths"][number];

export interface TeamData {
  team: TeamView;
  paths: PathList;
}

export async function loadTeam(): Promise<TeamData> {
  const [team, paths] = await Promise.all([get("/api/team"), get("/api/paths")]);
  return { team, paths };
}

/** Plans first, as the Paths page lists them, then the generated paths. */
export function columns(paths: PathList): PathRow[] {
  return [...paths.paths.filter((p) => p.kind === "plan"), ...paths.paths.filter((p) => p.kind !== "plan")];
}

export type MemberState = "passed" | "read" | "failed" | "stale" | "unread";

export function memberStates(m: TeamMember): Map<string, MemberState> {
  return new Map(m.report.progress.map((p) => [p.step, p.state]));
}

export interface Tally {
  done: number;
  changed: number;
  total: number;
}

/** A member's place in one path: steps read or passed, and steps changed since. */
export function tally(path: PathRow, states: Map<string, MemberState>): Tally {
  let done = 0;
  let changed = 0;
  for (const s of path.steps) {
    const st = states.get(s.id);
    if (st === "read" || st === "passed") done++;
    else if (st === "stale") changed++;
  }
  return { done, changed, total: path.steps.length };
}

/** "7 of 12, 1 changed since". */
export function tallyText(t: Tally): string {
  return `${t.done} of ${t.total}${t.changed ? `, ${t.changed} changed since` : ""}`;
}

export const problemsText = (n: number): string => (n === 0 ? "no problems" : n === 1 ? "1 problem" : `${n} problems`);

export const stateText: Record<MemberState, string> = {
  passed: "passed",
  read: "read",
  failed: "wrong answer",
  stale: "changed since",
  unread: "not read",
};

/** The `plan` the team view's fragment asks for, or null. */
export function teamLocation(hash: string): { team: boolean; plan: string | null } {
  const q = hash.indexOf("?");
  const base = q < 0 ? hash : hash.slice(0, q);
  const params = new URLSearchParams(q < 0 ? "" : hash.slice(q + 1));
  return { team: base === "#/progress" && params.get("view") === "team", plan: params.get("plan") || null };
}

export const teamHref = (plan?: string): string =>
  `#/progress?view=team${plan ? `&plan=${encodeURIComponent(plan)}` : ""}`;
