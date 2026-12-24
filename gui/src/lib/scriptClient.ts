import { invoke } from "@tauri-apps/api/core";

export interface ScriptBlock {
  path: string;
  code: string;
  line: number;
}
export interface Interpreter {
  id: string;
  language: string;
  interpreter: string;
  busy: boolean;
  stopping: boolean;
  progress?: string | null;
}
export interface ScriptResult {
  success: boolean;
  output: string;
  truncated: boolean;
  plots: string[];
  session: Interpreter | null;
}
export const scriptClient = {
  submit: (
    request: ScriptBlock & {
      workspaceId: string;
      sessionId: string | null;
      python: string | null;
      persistent: boolean;
    },
  ) => invoke<ScriptResult>("workbench_script_command", { request }),
  status: (workspaceId: string) =>
    invoke<Interpreter | null>("workbench_script_status", { workspaceId }),
  /** The Python that starts when none is chosen. */
  automaticPython: async () => {
    try {
      return await invoke<string | null>("workbench_automatic_python");
    } catch {
      return null;
    }
  },
  stop: (workspaceId: string, sessionId: string) =>
    invoke<void>("workbench_script_stop", { workspaceId, sessionId }),
  preview: (workspaceId: string, executionId: string, artifactId: string) =>
    invoke<string>("workbench_execution_preview", {
      workspaceId,
      executionId,
      artifactId,
    }),
  export: (name: string, data: string) =>
    invoke<string | null>("workbench_export_figure", { name, data }),
};
