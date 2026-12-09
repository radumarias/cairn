import { get, type Schemas } from "../../../api/client";

export type AgentList = Schemas["AgentList"];

/** Whether semantic search can run, and when it cannot, why in one sentence. */
export type Availability = { ready: true; agent: string } | { ready: false; reason: string };

/** Turns the detected agents into a yes, or a reason a person can act on. */
export function availability(list: AgentList): Availability {
  if (list.selected) return { ready: true, agent: list.selected };
  const found = list.agents.find((a) => a.installed);
  if (found) {
    const how = found.sign_in_command ? ` Run \`${found.sign_in_command}\`.` : "";
    return { ready: false, reason: `${found.id} is installed but not signed in.${how}` };
  }
  return { ready: false, reason: "No local agent found. Install Claude Code and sign in to rank results by meaning." };
}

/** Asks the server which agent is ready. A failure is a reason too: the search box keeps working. */
export async function loadAvailability(): Promise<Availability> {
  try {
    return availability(await get("/api/agents"));
  } catch {
    return { ready: false, reason: "Cairn could not check for a local agent, so only fuzzy search is on." };
  }
}
