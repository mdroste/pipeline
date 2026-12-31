import type { WorkbenchEvent } from "./workbench/runtimeTypes";
import { invoke } from "@tauri-apps/api/core";
import type { ContextItem } from "./deskClient";
export interface Followup {
  id: string;
  position: number;
  revision: number;
  request: {
    text: string;
    model: string | null;
    effort: string | null;
    binding: {
      runtimeRoot: string;
      presetId?: string | null;
      permissionProfile?: string | null;
    };
    context: { items: ContextItem[] };
    turnBudget: number;
  };
  state: string;
  fingerprint: string;
  result: unknown;
  /** Goes out by itself when the response it waits for completes. */
  automatic?: boolean;
  /** Its response stopped or failed, so it waits for Send now. */
  held?: boolean;
  /** The turn that carries it once sent has this submission ID. */
  submissionId?: string;
}
export interface FollowupContextReview {
  id: string;
  revision: number;
  request: Followup["request"];
  previousContext: { items: ContextItem[] };
  previousRoot: string;
  conversationTitle: string;
  workspaceName: string | null;
  conversationChanged: boolean;
  settingsChanged: boolean;
  modelReset: boolean;
  previousModel: string | null;
  settings: {
    preset: string;
    permissions: string;
    commandNetwork: boolean;
    modules: string[];
    instructions: string;
  };
  fingerprint: string;
}
export interface ResearchActivity {
  turns: {
    sessionId: string;
    workspaceId: string | null;
    title: string;
    threadId: string;
    turnId: string | null;
    state: string;
  }[];
  jobs: {
    id: string;
    workspaceId: string;
    title: string;
    adapter: string;
    state: string;
    owner: string | null;
  }[];
  pendingRequests: WorkbenchEvent[];
}

type FollowupAction =
  | { action: "list"; historyOffset: number }
  | {
      action: "enqueue";
      text: string;
      model: string | null;
      effort: string | null;
      operationId: string;
      /** Send it by itself when the response running now completes. */
      whenDone?: boolean;
    }
  | { action: "reviewContext"; id: string; revision: number }
  | { action: "run"; id: string; fingerprint: string }
  | { action: "steer"; id: string; fingerprint: string }
  | {
      action: "control";
      id: string;
      revision: number;
      control: "up" | "down" | "cancel" | "dismiss";
    }
  | { action: "reconcile"; id: string }
  | {
      action: "refreshContext";
      id: string;
      revision: number;
      fingerprint: string;
    }
  | {
      action: "branch";
      title: string;
      items: ContextItem[];
      operationId: string;
    };

interface FollowupResults {
  list: Followup[];
  enqueue: unknown;
  reviewContext: FollowupContextReview;
  run: unknown;
  steer: unknown;
  control: unknown;
  reconcile: unknown;
  refreshContext: unknown;
  branch: { session: { id: string } };
}

export const programClient = {
  activity: () => invoke<ResearchActivity>("workbench_research_activity"),
  queue: <T extends FollowupAction>(sessionId: string, action: T) =>
    invoke<FollowupResults[T["action"]]>("workbench_followups", {
      sessionId,
      action,
    }),
};
