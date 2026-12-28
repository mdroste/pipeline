// Sample coordinator reads for the full-app fixture. The request for input is
// deliberately rejected to exercise draft recovery without dispatching work.
import type { AutomationSummary } from "../../src/lib/automationClient";
import type {
  Chain,
  Receipt,
  Schedule,
  Scope,
  TaskRun,
  Trigger,
} from "../../src/lib/taskTypes";

export function automationFixture(
  empty: boolean,
  workspace: { id: string; name: string; root: string },
  session: { id: string; title: string },
) {
  const now = Math.floor(Date.now() / 1000);
  const scope: Scope = {
    sessionId: session.id,
    conversationTitle: session.title,
    workspaceId: workspace.id,
    projectName: workspace.name,
    runtimeRoot: workspace.root,
    permissionProfile: "workbench-inspect",
    connectionId: "codex",
    profiles: {},
    checks: {},
  };
  function summary(
    id: string,
    name: string,
    state: string,
    template: AutomationSummary["template"],
    minutes: number,
    reason: string | null = null,
  ): AutomationSummary {
    return {
      kind: "task",
      id,
      name,
      state,
      template,
      projectName: workspace.name,
      workspaceId: workspace.id,
      reason,
      updatedAt: now - minutes * 60,
      dueAt: null,
    };
  }
  const active = [
    summary(
      "table",
      "Revise the event-study appendix",
      "awaitingInput",
      "input",
      4,
      "Two decisions remain before updating the appendix.",
    ),
    summary(
      "checks",
      "Check county-pair estimates across alternative definitions of the commuting zone",
      "running",
      "review",
      9,
      "Reviewing Table 4 and its notes.",
    ),
    summary(
      "pause",
      "Compare border spillover estimates",
      "paused",
      "custom",
      47,
    ),
    summary("brief", "Summarize new working papers", "draft", "followUp", 124),
  ];
  const history = [
    summary(
      "revisions",
      "Re-review the revised Table 4",
      "finished",
      "review",
      42,
    ),
    summary(
      "memo",
      "Summarize the referee’s main concerns",
      "finished",
      "followUp",
      174,
    ),
    summary(
      "tables",
      "Check appendix table labels against the manuscript",
      "cancelled",
      "custom",
      1500,
    ),
    summary(
      "sensitivity",
      "Check sensitivity to the sample period",
      "failed",
      "review",
      2910,
      "The input file was moved.",
    ),
  ];
  const labels = [
    "Inspect the panel",
    "Check sample dates",
    "Check county identifiers",
    "Verify employment growth",
    "Review wage units",
    "Compare state counts",
    "Check crosswalks",
    "Inspect missing values",
    "Read Table 1",
    "Read Table 2",
    "Read Table 3",
    "Read Table 4",
    "Check the baseline",
    "Check weighted estimates",
    "Review treatment timing",
    "Check the event window",
    "Review placebo estimates",
    "Compare confidence bands",
    "Check table notes",
    "Reconcile the appendix",
  ];
  const prompts = [
    "Which clustering level should the main table use?",
    "Should we report the balanced sample in the appendix?",
  ];
  const receipts: Receipt[] = [...labels, ...prompts].map((label, index) => {
    const at = now - 3600 + index * 120;
    const input = index >= labels.length;
    const address = input
      ? "decisions/" + (index - labels.length) + "/choice" + index
      : "check" + index;
    return {
      sequence: index + 1,
      address,
      operation: "operation-" + index,
      stepId: address.split("/").pop()!,
      label,
      state: input ? "input" : "completed",
      startedAt: at,
      finishedAt: input ? null : at + 90,
      wakeAt: input ? now + (index - 19) * 5400 : null,
      output: null,
      error: null,
    };
  });
  const chain: Chain = {
    schemaVersion: 1,
    name: "Check the revised tables",
    description: "Check the tables in the paper against the saved estimates.",
    limits: {
      maxActions: 32,
      deadlineHours: 24,
      actionTimeoutSecs: 900,
      maxApiCostCents: 1500,
    },
    steps: [
      {
        kind: "workspace",
        id: "check",
        label: "Check the tables",
        prompt:
          "Compare the sample counts and confidence intervals with the latest output.",
      },
    ],
  };
  const get = (id: string): TaskRun => {
    const row = [...active, ...history].find((r) => r.id === id)!;
    const ask = id === "table";
    return {
      ...row,
      revision: 2,
      state: ask ? "waiting" : row.state,
      sessionId: session.id,
      scope,
      scheduleId: null,
      createdAt: row.updatedAt - 3600,
      inputs: {},
      deadlineAt: now + 86400,
      chain: ask
        ? {
            ...chain,
            steps: [
              ...receipts.slice(0, 20).map(({ stepId, label }) => ({
                id: stepId,
                label,
                kind: "workspace" as const,
                prompt: label,
              })),
              {
                id: "decisions",
                label: "Confirm the specifications",
                kind: "parallel",
                branches: receipts
                  .slice(20)
                  .map(({ stepId, label }) => [
                    { id: stepId, label, kind: "input", prompt: label },
                  ]),
              },
            ],
          }
        : chain,
      progress: {
        receipts: ask
          ? Object.fromEntries(receipts.map((r) => [r.address, r]))
          : {},
        outputs: {},
        actions: ask ? 20 : 0,
        limitReached: false,
      },
    };
  };
  const nextDay = new Date((now + 86400) * 1000);
  nextDay.setUTCHours(14, 0, 0, 0);
  const schedules: Schedule[] = [
    {
      id: "daily",
      name: "Scan new working papers",
      enabled: true,
      revision: 1,
      scope,
      chain,
      trigger: {
        kind: "calendar",
        timezone: "America/New_York",
        hour: 9,
        minute: 0,
        weekdays: [0, 1, 2, 3, 4, 5, 6],
      },
      nextDueAt: nextDay.getTime() / 1000,
      lastRun: {
        id: "memo",
        state: "finished",
        updatedAt: nextDay.getTime() / 1000 - 86400 + 84,
      },
    },
    {
      id: "on-change",
      name: "Recheck the event-study appendix",
      enabled: true,
      revision: 1,
      scope,
      chain,
      trigger: {
        kind: "event",
        on: { event: "files", pattern: "paper/*.tex" },
        settleSeconds: 60,
      },
      nextDueAt: now - 180,
      pendingEvent: {
        kind: "files",
        summary: "Changed paper/appendix.tex",
        at: now - 240,
        count: 1,
      },
      blockingRun: { id: "table", state: "awaitingInput" },
      lastRun: { id: "table", state: "awaitingInput", updatedAt: now - 240 },
    },
    {
      id: "paused",
      name: "Refresh the robustness memo",
      enabled: false,
      revision: 1,
      scope,
      chain,
      trigger: {
        kind: "calendar",
        timezone: "America/Chicago",
        hour: 16,
        minute: 30,
        weekdays: [4],
      },
      nextDueAt: null,
      lastRun: { id: "revisions", state: "finished", updatedAt: now - 172800 },
    },
    {
      id: "new",
      name: "Summarize new repository changes",
      enabled: true,
      revision: 1,
      scope,
      chain,
      trigger: { kind: "event", on: { event: "commits" }, settleSeconds: 180 },
      nextDueAt: null,
    },
  ];
  return {
    automation_list: ({
      view,
      filters,
      offset,
    }: {
      view: string;
      offset: number;
      filters?: {
        workspaceId?: string;
        kind?: string;
        template?: string;
        states?: string[];
        query?: string;
      };
    }) => {
      const rows = view === "history" ? history : empty ? [] : active;
      return rows
        .filter(
          (r) =>
            (!filters?.workspaceId || r.workspaceId === filters.workspaceId) &&
            (!filters?.kind || filters.kind === r.kind) &&
            (!filters?.template || filters.template === r.template) &&
            (!filters?.states?.length || filters.states.includes(r.state)) &&
            (!filters?.query ||
              r.name.toLowerCase().includes(filters.query.toLowerCase())),
        )
        .slice(offset, offset + 50);
    },
    task_get: ({ id }: { id: string }) => get(id),
    task_background: true,
    task_input: () => {
      throw new Error("Couldn’t save your answer. Try again.");
    },
    task_schedules: empty ? [] : schedules,
    task_saved_chains: empty
      ? []
      : [
          { id: "tables", chain },
          { id: "memo", chain: { ...chain, name: "Write a referee memo" } },
        ],
    task_preview_times: ({ trigger }: { trigger: Trigger }) => {
      if (trigger.kind === "now" || trigger.kind === "event") return [];
      if (trigger.kind === "once") return [trigger.at];
      return [0, 1, 2].map((n) => nextDay.getTime() / 1000 + n * 86400);
    },
    task_validate_chain: ({ json }: { json: string }) => JSON.parse(json),
    task_prepare: ({
      request,
    }: {
      request: { chain: Chain; inputs: TaskRun["inputs"]; trigger: Trigger };
    }) => ({
      ...get("brief"),
      chain: request.chain,
      name: request.chain.name,
      inputs: { ...request.inputs, __trigger: request.trigger },
    }),
  };
}
