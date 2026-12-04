import type { LogEntry, UsageState } from "../../lib/reviewRuntimeTypes";

export type WorkspaceTab =
  "report" | "provenance" | "issues" | "sources" | "runlog";
export type OutputView = "clean" | "raw";

/** Where a run keeps its log; the manifest calls it "Console log". */
export const RUN_LOG_PATH = "logs/run.log";

/** The log the console followed, for the run that just finished. */
export interface LiveRunLog {
  logs: LogEntry[];
  usage: UsageState;
}
