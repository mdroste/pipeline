// The past runs of a project's commands. A row says how a run ended, and
// whether Stata may still be running after it; what a run used, printed and
// wrote stays behind Details, and loads when that opens.
import { useEffect, useRef, useState } from "react";
import Figures, { figures } from "../project-surface/Figures";
import { runOutcomeLabel } from "../../lib/workStatus";
import { dateTimeLabel, relativeTime } from "../../lib/time";
import { executionClient } from "../../lib/workbench/executionClient";
import type {
  ExecutionProfile,
  ResearchExecution,
} from "../../lib/workbench/executionTypes";
import {
  ADAPTER_OPTIONS,
  STATA_CLEANUP_NOTICE,
  stataUsesLauncher,
} from "../../lib/workbench/toolchains";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { Button, Fact, Facts, Fold, Notice } from "../../ui";
import ExecutionEvidence from "./ExecutionEvidence";
import RunOutput from "./RunOutput";
import { commandLine, plainLabel } from "./format";

const adapterLabel = (adapter: string) =>
  ADAPTER_OPTIONS.find((option) => option.value === adapter)?.label ?? adapter;

/** Color only for a run that went wrong or was stopped. */
const OUTCOME_COLOR: Partial<Record<ResearchExecution["outcome"], string>> = {
  failed: "text-danger",
  timed_out: "text-danger",
  interrupted: "text-warning",
  outcome_unknown: "text-warning",
};

export default function RunHistory({
  workspaceId,
  executions,
  profiles,
  targetId,
  targetRequest,
  onError,
}: {
  workspaceId: string;
  executions: ResearchExecution[];
  profiles: ExecutionProfile[];
  /** The run to open and scroll to. */
  targetId?: string;
  /** Changes with each request to open the target, even for the same run. */
  targetRequest?: number;
  onError: (message: string) => void;
}) {
  const [openRuns, setOpenRuns] = useState<ReadonlySet<string>>(new Set());
  // The `open` prop opens the target when it first renders. A repeat request
  // for the same run leaves that prop unchanged, so it opens the row here.
  const details = useRef(new Map<string, HTMLDetailsElement>());
  useEffect(() => {
    if (!targetId) return;
    const row = details.current.get(targetId);
    if (!row) return;
    row.open = true;
    row.closest("li")?.scrollIntoView?.({ block: "nearest" });
  }, [targetId, targetRequest]);
  const toggle = (id: string, open: boolean) =>
    setOpenRuns((old) => {
      const next = new Set(old);
      if (open) next.add(id);
      else next.delete(id);
      return next;
    });
  const nameOf = (run: ResearchExecution) =>
    profiles.find((profile) => profile.id === run.profileId)?.name;
  return (
    <ul className="divide-y divide-line">
      {executions.map((run) => {
        const name = nameOf(run);
        const when = run.endedAt ?? run.startedAt ?? run.createdAt;
        const active = run.outcome === "queued" || run.outcome === "running";
        return (
          <li key={run.id} className="py-2.5">
            <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
              <div className="min-w-0 flex-1 basis-56 [overflow-wrap:anywhere]">
                <p className="text-ui-label font-medium text-ink">
                  {name ?? adapterLabel(run.adapter)}
                </p>
                <code className="block font-mono text-ui-meta text-ink-muted select-text">
                  {commandLine(run.command)}
                </code>
                <p className="mt-0.5 text-ui-meta text-ink-muted">
                  <span className={OUTCOME_COLOR[run.outcome] ?? "text-ink"}>
                    {runOutcomeLabel(run.outcome)}
                  </span>
                  {name && ` · ${adapterLabel(run.adapter)}`}
                  {relativeTime(when) && (
                    <>
                      {" · "}
                      <time title={dateTimeLabel(when)}>
                        {relativeTime(when)}
                      </time>
                    </>
                  )}
                </p>
                {active &&
                  run.adapter === "stata" &&
                  stataUsesLauncher(run.command) && (
                    <p className="mt-1 text-ui-meta text-ink-muted">
                      Stopping gives the Stata launcher up to 30 seconds to exit
                      on its own before it is forced to stop.
                    </p>
                  )}
                {run.validation.stataCleanupRequired === true && (
                  <Notice
                    tone="error"
                    variant="inline"
                    role="status"
                    className="mt-1"
                  >
                    {STATA_CLEANUP_NOTICE}
                  </Notice>
                )}
              </div>
              {active && (
                <Button
                  size="sm"
                  onClick={() =>
                    void executionClient
                      .cancelExecution(run.id)
                      .catch((error) => onError(workbenchErrorMessage(error)))
                  }
                >
                  Stop run
                </Button>
              )}
            </div>
            <Fold
              title="Details"
              variant="quiet"
              className="mt-1.5"
              ref={(row) => {
                if (row) details.current.set(run.id, row);
                else details.current.delete(run.id);
              }}
              open={targetId === run.id}
              onToggle={(open) => toggle(run.id, open)}
            >
              <div className="space-y-2">
                <Facts className="text-ui-meta">
                  {run.exitStatus != null && (
                    <Fact label="Exit code">{run.exitStatus}</Fact>
                  )}
                  {run.inputManifest.snapshotConsistency ===
                  "captured_inputs_verified" ? (
                    <>
                      <Fact label="Inputs">Listed inputs checked</Fact>
                      <Fact label="Permissions">
                        Your computer’s permissions
                      </Fact>
                    </>
                  ) : (
                    <Fact label="Inputs">
                      Captured:{" "}
                      {plainLabel(
                        run.snapshotConsistency ?? "uncertain",
                      ).toLowerCase()}
                    </Fact>
                  )}
                </Facts>
                {openRuns.has(run.id) && (
                  <div className="space-y-2 text-ui-meta">
                    <Figures
                      items={figures(workspaceId, run)}
                      history={executions
                        .filter(
                          (older) =>
                            older.profileId &&
                            older.profileId === run.profileId &&
                            older.id !== run.id,
                        )
                        .flatMap((older) => figures(workspaceId, older))}
                    />
                    <RunOutput workspaceId={workspaceId} run={run} />
                    <ExecutionEvidence workspaceId={workspaceId} run={run} />
                  </div>
                )}
              </div>
            </Fold>
          </li>
        );
      })}
    </ul>
  );
}
