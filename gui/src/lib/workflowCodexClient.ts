import { invoke } from "@tauri-apps/api/core";

export interface WorkflowCodexStatus {
  /** Null when no Review runtime is running: the list was read from disk. */
  epoch: number | null;
  unresolvedAttempts?: Array<{ id: string; label: string; state: string }>;
}

type Attempt = { id: string; epoch: number | null };

/** Review recovery commands use the Review runtime's attempt records. */
export const workflowCodexClient = {
  status: () => invoke<WorkflowCodexStatus>("workflow_codex_status"),
  reconcile: (args: Attempt) =>
    invoke<{
      status: string;
      /** The turn finished, so the attempt no longer blocks review calls. */
      resolved: boolean;
      preview: string;
      recordPath: string;
    }>("workflow_codex_reconcile_attempt", args),
  acknowledge: (args: Attempt) =>
    invoke<void>("workflow_codex_acknowledge_attempt", args),
  /** Shows the attempt's saved record in the file manager, by identity. */
  reveal: (id: string) => invoke<void>("workflow_codex_reveal_attempt", { id }),
};
