/** Shared list and selection records, with the list's Type names and status
 *  filter groups. Detail reads and controls keep their owning clients;
 *  status words come from workStatus. */
import { invoke } from "@tauri-apps/api/core";
import { taskClient } from "./taskClient";
import { missionClient, type Mission } from "./missionClient";
import {
  discoveryClient,
  discoveryTitle,
  type DiscoveryRun,
} from "./discoveryClient";
import type { TaskRun } from "./taskTypes";
import { withPlainReasons } from "./workbenchError";
import { GROUP_LABELS, workStatus } from "./workStatus";

export type AutomationKind = "task" | "research" | "discovery";
export type AutomationRef = { kind: AutomationKind; id: string };
export interface AutomationSummary extends AutomationRef {
  name: string;
  state: string;
  reason: string | null;
  updatedAt: number;
  dueAt: number | null;
  projectName?: string | null;
  workspaceId?: string | null;
  shortlistCount?: number | null;
  /** A step automation's starting point; null for other kinds. */
  template?: AutomationTemplate | null;
}
/** The New automation starting point a step automation was made from. */
export type AutomationTemplate = "review" | "followUp" | "input" | "custom";
export type AutomationDetail =
  | { kind: "task"; run: TaskRun }
  | { kind: "research"; run: Mission }
  | { kind: "discovery"; run: DiscoveryRun };

/** The Type column: the starting point the researcher chose. */
export type AutomationType = AutomationTemplate | "research" | "discovery";
export const AUTOMATION_TYPES: { id: AutomationType; label: string }[] = [
  { id: "review", label: "Review and revise" },
  { id: "followUp", label: "Follow up" },
  { id: "input", label: "Wait for input" },
  { id: "custom", label: "Custom steps" },
  { id: "research", label: "Investigation" },
  { id: "discovery", label: "Discovery" },
];
const TYPE_LABELS = Object.fromEntries(
  AUTOMATION_TYPES.map(({ id, label }) => [id, label]),
) as Record<AutomationType, string>;

/** A step automation without a recognized starting point reads as custom. */
function automationType(
  run: Pick<AutomationSummary, "kind" | "template">,
): AutomationType {
  return run.kind === "task" ? (run.template ?? "custom") : run.kind;
}
export const automationTypeLabel = (
  run: Pick<AutomationSummary, "kind" | "template">,
) => TYPE_LABELS[automationType(run)];

/** Status filter groups per list. Each maps to the raw states it covers;
 *  the labels are the shared workStatus words. */
export interface AutomationStatusGroup {
  id: string;
  label: string;
  states: string[];
}
export const AUTOMATION_STATUS_GROUPS: Record<
  "active" | "history",
  AutomationStatusGroup[]
> = {
  active: [
    {
      id: "needs-you",
      label: GROUP_LABELS.attention,
      states: [
        "attention",
        "awaitingInput",
        "awaitingSelection",
        "awaitingApproval",
        "waitingForApproval",
        "interrupted",
        "unknown",
      ],
    },
    {
      id: "running",
      label: GROUP_LABELS.running,
      states: ["running", "starting", "stopping", "cancelling"],
    },
    {
      id: "waiting",
      label: GROUP_LABELS.waiting,
      states: ["queued", "waiting", "retrying", "paused", "scheduled"],
    },
    { id: "ready", label: GROUP_LABELS.ready, states: ["draft", "ready"] },
  ],
  history: [
    {
      id: "finished",
      label: "Finished",
      states: ["finished", "completed", "partial"],
    },
    {
      id: "stopped",
      label: "Stopped",
      states: ["cancelled", "stopped", "blocked"],
    },
    { id: "failed", label: "Failed", states: ["failed"] },
    { id: "limit", label: "Limit reached", states: ["exhausted"] },
  ],
};

/** The Automations page filters, also saved in Dashboard sections. `kind`
 *  holds an AutomationType id and `state` a status group id; saved sections
 *  may still hold a plain kind ("task") or one raw state. */
export interface AutomationListFilters {
  query: string;
  project: string;
  kind: string;
  state: string;
}

const isType = (value: string): value is AutomationType =>
  AUTOMATION_TYPES.some(({ id }) => id === value);
const statusGroup = (view: "active" | "history", id: string) =>
  AUTOMATION_STATUS_GROUPS[view].find((group) => group.id === id);

/** Translates page filters into the backend's kind, template and states. */
export function automationListQuery(
  view: "active" | "history",
  filters: AutomationListFilters,
) {
  const type = isType(filters.kind) ? filters.kind : null;
  const group = statusGroup(view, filters.state);
  return {
    query: filters.query,
    project: filters.project,
    kind:
      type === "research" || type === "discovery"
        ? type
        : type
          ? "task"
          : filters.kind,
    template: type && type !== "research" && type !== "discovery" ? type : "",
    state: group ? "" : filters.state,
    states: group?.states ?? [],
  };
}

/** Labels for saved filters: a type, a status group, or a legacy value. */
export function automationFilterLabels(
  view: "active" | "history",
  filters: Pick<AutomationListFilters, "kind" | "state">,
): { type: string | null; status: string | null } {
  return {
    type: !filters.kind
      ? null
      : isType(filters.kind)
        ? TYPE_LABELS[filters.kind]
        : filters.kind === "task"
          ? "Step automations"
          : filters.kind,
    status: !filters.state
      ? null
      : (statusGroup(view, filters.state)?.label ??
        workStatus(filters.state).label),
  };
}

/** States that end an automation of each kind: the History half of `PAGE` in
 *  orchestration/store/automations.rs, which splits the two lists. */
const ENDED: Record<AutomationRef["kind"], readonly string[]> = {
  task: ["finished", "cancelled", "failed"],
  research: ["completed", "exhausted", "stopped"],
  discovery: [
    "completed",
    "partial",
    "exhausted",
    "blocked",
    "failed",
    "cancelled",
  ],
};

/** The list that holds an automation: Active, or History once it ended. */
export const automationListView = (
  kind: AutomationRef["kind"],
  state: string,
): "active" | "history" => (ENDED[kind].includes(state) ? "history" : "active");

/** Whether a read failed because the automation is gone, as after a delete
 *  in another window. The words are `store::DELETED` in the backend. */
export const isDeletedAutomation = (error: unknown) =>
  String(error).includes("This automation was deleted.");

/** Clears away a draft that an edited setup replaced, so that it isn't left
 *  under Ready to start. What can't be removed stays there, to delete by hand. */
export async function discardDraft(kind: "task" | "research", id: string) {
  try {
    const draft =
      kind === "task" ? await taskClient.get(id) : await missionClient.get(id);
    if (draft.state !== "draft") return;
    if ("chain" in draft) await taskClient.control(draft, "stop");
    else await missionClient.control(draft, "stop");
    await automationClient.delete({ kind, id });
  } catch {
    /* The replacement is ready either way. */
  }
}

export const automationClient = {
  list: (
    view: string,
    offset = 0,
    filters?: {
      query: string;
      project: string;
      kind: string;
      state: string;
      /** Any of these states. */
      states?: string[];
      template?: string;
      workspaceId?: string;
      attentionOnly?: boolean;
    },
  ) =>
    invoke<AutomationSummary[]>("automation_list", {
      view,
      offset,
      ...(filters ? { filters } : {}),
    })
      .then(withPlainReasons)
      // A discovery's list name is the start of its topic; show its short name.
      .then((rows) =>
        rows.map((row) =>
          row.kind === "discovery"
            ? { ...row, name: discoveryTitle(row.name) }
            : row,
        ),
      ),
  get: async (ref: AutomationRef): Promise<AutomationDetail> => {
    if (ref.kind === "research")
      return { kind: "research", run: await missionClient.get(ref.id) };
    if (ref.kind === "discovery")
      return { kind: "discovery", run: await discoveryClient.get(ref.id) };
    return { kind: "task", run: await taskClient.get(ref.id) };
  },
  /** Deletes a finished or stopped automation for good. */
  delete: ({ kind, id }: AutomationRef) =>
    invoke<void>("automation_delete", { kind, id }),
};
