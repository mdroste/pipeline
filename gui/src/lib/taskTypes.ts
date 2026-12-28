export type Json =
  null | boolean | number | string | Json[] | { [key: string]: Json };
export type Binding =
  | { kind: "literal"; value: Json }
  | { kind: "output"; step: string; pointer?: string }
  | { kind: "input"; key: string }
  | { kind: "firstAvailable"; values: Binding[] };
export type Condition =
  | { op: "equals"; left: Binding; right: Json }
  | { op: "lessThan"; left: Binding; right: number }
  | { op: "exists"; value: Binding }
  | { op: "all" | "any"; conditions: Condition[] }
  | { op: "not"; condition: Condition };
export type Step = { id: string; label: string } & (
  | { kind: "workspace"; prompt: string; model?: string; effort?: string }
  | {
      kind: "snapshot";
      input: Binding;
      filename: string;
      requireChange?: boolean;
    }
  | {
      kind: "review";
      input: Binding;
      profileId: string;
      interpretation?: string;
      variables?: Record<string, string>;
    }
  | { kind: "check"; profileId: string }
  | { kind: "capturedCheck"; planId: string }
  | { kind: "literatureLookup"; query: string }
  | { kind: "paperSearch"; query: string; days?: number }
  | { kind: "digest"; days?: number }
  | { kind: "deliver"; input: Binding }
  | { kind: "delay"; seconds: number }
  | { kind: "until"; at: number }
  | { kind: "input"; prompt: string; timeoutSeconds?: number }
  | { kind: "if"; condition: Condition; thenSteps: Step[]; elseSteps?: Step[] }
  | { kind: "repeat"; maxIterations: number; until: Condition; steps: Step[] }
  | {
      kind: "while";
      maxIterations: number;
      condition: Condition;
      steps: Step[];
    }
  | { kind: "parallel"; branches: Step[][] }
  | { kind: "forEach"; input: Binding; maxItems: number; steps: Step[] }
  | { kind: "chain"; chain: Chain }
);
export interface Chain {
  schemaVersion: 1;
  name: string;
  description: string;
  steps: Step[];
  limits: {
    maxApiCostCents?: number;
    maxActions: number;
    deadlineHours: number;
    actionTimeoutSecs: number;
  };
}
export type Trigger =
  | { kind: "now" }
  | { kind: "once"; at: number }
  | { kind: "interval"; seconds: number; anchor: number }
  | {
      kind: "calendar";
      timezone: string;
      hour: number;
      minute: number;
      weekdays: number[];
    }
  | { kind: "event"; on: EventMatch; settleSeconds: number };
export type EventOutcome = "any" | "succeeded" | "failed";
/** What an event schedule waits for in its conversation's project. */
export type EventMatch =
  | { event: "build"; outcome: EventOutcome }
  | {
      event: "run";
      profileId?: string;
      /** The profile's name when the schedule was saved, for display. */
      profileName?: string;
      outcome: EventOutcome;
    }
  | { event: "files"; pattern: string }
  | { event: "commits" };
/** What an event schedule's next run answers, while it waits to start. */
export interface PendingEvent {
  kind: EventMatch["event"];
  summary: string;
  at: number;
  count: number;
}
export interface TaskSummary {
  projectScope?: { workspaceId: string | null };
  id: string;
  revision: number;
  name: string;
  state: string;
  reason: string | null;
  createdAt: number;
  updatedAt: number;
  dueAt: number | null;
  sessionId: string | null;
  scheduleId: string | null;
}
export interface Receipt {
  sequence?: number;
  address: string;
  stepId: string;
  label: string;
  state: string;
  operation: string;
  startedAt: number;
  finishedAt: number | null;
  wakeAt: number | null;
  output: Json;
  error: string | null;
  child?: Json;
}
export interface Scope {
  conversationTitle?: string;
  projectName?: string;
  connectionId?: string | null;
  permissionProfile?: string;
  reviewModels?: Record<string, import("./reviewModelTypes").RosterEntry[]>;
  sessionId: string | null;
  workspaceId: string | null;
  runtimeRoot: string | null;
  profiles: Record<string, { profileName: string }>;
  checks: Record<string, string>;
}
export interface TaskRun extends TaskSummary {
  missionId?: string;
  chain: Chain;
  scope: Scope;
  inputs: Record<string, Json>;
  progress: {
    receipts: Record<string, Receipt>;
    outputs: Record<string, Json>;
    actions: number;
    limitReached: boolean;
    /** Steps allowed beyond the limit, from each retry past it. */
    extraActions?: number;
    groupDeadlines?: Record<string, number>;
  };
  deadlineAt: number;
}
/** What a schedule does when its last run needs attention. */
export type AfterFailure = "wait" | "continue";
export interface Schedule {
  id: string;
  revision: number;
  name: string;
  enabled: boolean;
  chain: Chain;
  scope: Scope;
  trigger: Trigger;
  nextDueAt: number | null;
  blockingRun?: { id: string; state: string } | null;
  /** The newest run, whatever became of it. */
  lastRun?: { id: string; state: string; updatedAt: number } | null;
  pendingEvent?: PendingEvent | null;
  /** Absent means "wait". */
  afterFailure?: AfterFailure;
}
/** What editing a schedule can change besides its timing. */
export interface ScheduleEdit {
  chain?: Chain;
  afterFailure?: AfterFailure;
}
export interface TaskEvent {
  sequence: number;
  at: number;
  kind: string;
  detail: string;
  attempts?: Receipt[];
}
export interface SessionChoice {
  connectionId?: import("./connections").ConnectionId;
  id: string;
  title: string;
  workspaceName: string | null;
  workspaceId?: string | null;
}
export interface TaskProposal {
  id: string;
  chain: { name: string };
}
