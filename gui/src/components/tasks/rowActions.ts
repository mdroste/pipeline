/** What a row of the Automations list can do without opening its details: the
 * controls its pane shows in that state. Each reads the automation first,
 * because a list row has neither its revision nor its conversation. */
import {
  automationClient,
  type AutomationDetail,
  type AutomationKind,
  type AutomationRef,
} from "../../lib/automationClient";
import { discoveryClient } from "../../lib/discoveryClient";
import { missionClient } from "../../lib/missionClient";
import { taskClient } from "../../lib/taskClient";

export type RowControl = "pause" | "resume" | "stop";

/** The listed states of each kind that its pane offers Pause in. */
const PAUSABLE: Record<AutomationKind, readonly string[]> = {
  task: ["queued", "running", "waiting", "awaitingInput", "retrying"],
  research: ["queued", "running", "waiting", "awaitingInput", "retrying"],
  discovery: ["running", "awaitingSelection", "retrying"],
};

/** The controls of an automation on Active. */
export function rowControls(kind: AutomationKind, state: string): RowControl[] {
  return [
    ...(PAUSABLE[kind].includes(state) ? (["pause"] as const) : []),
    ...(state === "paused" ? (["resume"] as const) : []),
    ...(state === "stopping" || state === "cancelling"
      ? []
      : (["stop"] as const)),
  ];
}

export async function controlAutomation(
  ref: AutomationRef,
  action: RowControl,
) {
  const detail = await automationClient.get(ref);
  switch (detail.kind) {
    case "task":
      return taskClient.control(detail.run, action);
    case "research":
      return missionClient.control(detail.run, action);
    case "discovery":
      return discoveryClient.control(detail.run, action);
  }
}

/** The conversation an automation came from. One made of steps can have none. */
export const conversationOf = (detail: AutomationDetail) =>
  detail.kind === "task"
    ? detail.run.scope.sessionId
    : detail.run.sourceSessionId;
