import { displayPath } from "../../lib/displayPath";
import { useEffect, useRef, useState } from "react";
import {
  projectClient,
  type HostExecutionPreview,
} from "../../lib/projectClient";
import { studioClient, type JobStatus } from "../../lib/studioClient";
import { executionClient } from "../../lib/workbench/executionClient";
import {
  STATA_CLEANUP_NOTICE,
  stataUsesLauncher,
} from "../../lib/workbench/toolchains";
import type {
  ExecutionProfile,
  ResearchExecution,
} from "../../lib/workbench/executionTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { copyText } from "../../lib/clipboard";
import { MenuGroups, MenuItem } from "../../ui/Menu";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { plainLabel } from "../research-panel/format";
import ReportIssueLink from "../ReportIssueLink";
import { Button, Notice } from "../../ui";
import { panel, Inspect, useAction, useRevealOnError } from "./shared";
import JobLog, { ACTIVE_JOB_STATES, failureReasons } from "./JobLog";

const ACTIVE_POLL_MS = 1500;
const RUNNING_POLL_MS = 5000;
const IDLE_POLL_MS = 10_000;
const OWNER_LABELS: Record<JobStatus["owner"], string> = {
  turn: "Conversation",
  detached: "Background job",
  unknown: "Unknown source",
};
export function JobLauncher({
  profile,
  onQueued,
}: {
  profile: ExecutionProfile;
  onQueued?: (job: ResearchExecution) => void;
}) {
  const [preview, setPreview] = useState<HostExecutionPreview | null>(null);
  const { error, busy, run } = useAction();
  const errorRef = useRevealOnError(error);
  useEffect(() => setPreview(null), [profile.id, profile.revision]);
  return (
    <div className="space-y-2">
      <Button
        disabled={busy}
        onClick={() =>
          void run(async () =>
            setPreview(await projectClient.previewExecution(profile.id)),
          )
        }
      >
        Review {profile.testStatus === "passed" ? "run" : "test run"}
      </Button>
      {error && (
        <Notice ref={errorRef} tone="error" role="alert">
          {error}
          <ReportIssueLink />
        </Notice>
      )}
      {preview && (
        <div className={panel}>
          <p className="text-sm font-medium">
            Run locally while Pipeline stays open
          </p>
          <pre className="whitespace-pre-wrap break-words text-xs">
            {preview.command.join(" ")}
          </pre>
          <p className="break-all text-xs">
            Working directory: {displayPath(preview.cwd)}
          </p>
          <p className="text-xs">{preview.boundary}</p>
          <Inspect
            value={{
              inputs: preview.inputs,
              launch: preview.launch,
              outputs: preview.outputs,
            }}
            label="Declared inputs, launcher and expected outputs"
          />
          <p className="text-xs">
            This job keeps running if you stop the assistant. Use Stop job to
            cancel it. Quitting Pipeline stops all local jobs.
          </p>
          <Button
            variant="primary"
            disabled={busy}
            onClick={() =>
              void run(async () => {
                await projectClient.authorizeExecution(
                  profile.id,
                  preview.fingerprint,
                );
                const e = await executionClient.runExecution({
                  profileId: profile.id,
                  sessionId: null,
                  testOnly: profile.testStatus !== "passed",
                  operationId: `job-${crypto.randomUUID()}`,
                });
                setPreview(null);
                onQueued?.(e);
              })
            }
          >
            Authorize and start{" "}
            {profile.testStatus === "passed" ? "job" : "test"}
          </Button>
        </div>
      )}
    </div>
  );
}
/** Outputs a run left alone although they can't be shown to be current. */
function staleOutputs(job: JobStatus): string[] {
  const outputs = job.execution.validation.unchangedPreexistingOutputs;
  return Array.isArray(outputs) ? outputs.map(String) : [];
}
const stoppable = (job: JobStatus) => ["queued", "running"].includes(job.state);
/** The researcher has seen this unknown outcome; it stays unknown. */
const dismissed = (job: JobStatus) =>
  job.execution.validation.dismissedAt != null;
const dismissable = (job: JobStatus) =>
  job.state === "unknown" && !dismissed(job);
/** A job's buttons on right-click, with a way to copy its command. */
function JobMenuItems({
  job,
  onShowLog,
  onStop,
  onReconcile,
  onDismiss,
}: {
  job: JobStatus;
  onShowLog: (id: string) => void;
  onStop: (job: JobStatus) => void;
  onReconcile: (job: JobStatus) => void;
  onDismiss: (job: JobStatus) => void;
}) {
  return (
    <MenuGroups
      groups={[
        [
          <MenuItem onSelect={() => onShowLog(job.execution.id)}>
            Show log
          </MenuItem>,
        ],
        [
          stoppable(job) && (
            <MenuItem onSelect={() => onStop(job)}>Stop job</MenuItem>
          ),
          job.canReconcile && (
            <MenuItem onSelect={() => onReconcile(job)}>
              Record outputs
            </MenuItem>
          ),
          dismissable(job) && (
            <MenuItem onSelect={() => onDismiss(job)}>Dismiss</MenuItem>
          ),
        ],
        [
          <MenuItem
            onSelect={() =>
              void copyText(job.execution.command.join(" "), "command")
            }
          >
            Copy command
          </MenuItem>,
        ],
      ]}
    />
  );
}
export default function Jobs({
  workspaceId,
  onCompleted,
  visible = true,
  quiet = false,
}: {
  workspaceId: string;
  onCompleted: () => void;
  visible?: boolean;
  /** Stay out of the way unless a job is running or needs a look. */
  quiet?: boolean;
}) {
  const [jobs, setJobs] = useState<JobStatus[]>([]);
  const [selected, setSelected] = useState("");
  const [open, setOpen] = useState(false);
  const { error, run, setError } = useAction();
  const errorRef = useRevealOnError(error);
  const menu = useContextMenu<JobStatus>();
  const stop = (job: JobStatus) =>
    void run(() => executionClient.cancelExecution(job.execution.id));
  const reconcile = (job: JobStatus) =>
    void run(() => studioClient.reconcile(workspaceId, job.execution.id));
  const dismiss = (job: JobStatus) =>
    void run(async () => {
      const execution = await studioClient.dismiss(
        workspaceId,
        job.execution.id,
      );
      setJobs((current) =>
        current.map((j) =>
          j.execution.id === execution.id ? { ...j, execution } : j,
        ),
      );
    });
  // Survives hiding, so a job that ended meanwhile still triggers a refresh.
  const completed = useRef<{ workspaceId: string; key: string } | null>(null);
  const callback = useRef(onCompleted);
  callback.current = onCompleted;
  useEffect(() => {
    if (!visible) return;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    let running = false;
    const refresh = async () => {
      // Finish a paper build even while the native window loses visibility.
      if (document.visibilityState === "hidden" && !quiet) {
        timer = setTimeout(() => void refresh(), IDLE_POLL_MS);
        return;
      }
      try {
        const next = await studioClient.jobs(workspaceId);
        if (disposed) return;
        setJobs(next);
        running = next.some((j) => ACTIVE_JOB_STATES.includes(j.state));
        const key = next.map((j) => `${j.execution.id}:${j.state}`).join("|");
        const previous = completed.current;
        if (previous?.workspaceId === workspaceId && key !== previous.key) {
          callback.current();
        }
        completed.current = { workspaceId, key };
      } catch (e) {
        if (!disposed) setError(workbenchErrorMessage(e));
      }
      // Collapsed, check less often: enough to notice a job ending or a
      // newly queued one.
      const delay =
        open || (quiet && running)
          ? ACTIVE_POLL_MS
          : running
            ? RUNNING_POLL_MS
            : IDLE_POLL_MS;
      if (!disposed) timer = setTimeout(() => void refresh(), delay);
    };
    void refresh();
    return () => {
      disposed = true;
      clearTimeout(timer);
    };
  }, [visible, open, workspaceId, setError, quiet]);
  const active = jobs.filter((j) => ACTIVE_JOB_STATES.includes(j.state));
  // Jobs are newest first, so an older failure stops mattering once repaired.
  // A dismissed unknown outcome no longer asks for a look.
  const undismissed = jobs.filter((j) => !dismissed(j));
  const settled =
    quiet &&
    !active.length &&
    (undismissed[0]?.execution.outcome ?? "completed") === "completed" &&
    !undismissed.some((j) => j.canReconcile);
  const hidden = (settled || !jobs.length) && !error;
  // A panel that disappears while expanded must not keep polling or reading
  // a log as if it were open, and it comes back collapsed.
  useEffect(() => {
    if (hidden) setOpen(false);
  }, [hidden]);
  if (hidden) return null;
  return (
    <details
      className="project-jobs"
      open={open}
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer text-ink-muted">
        Local jobs · {active.length} active · {jobs.length} retained
      </summary>
      {error && (
        <Notice ref={errorRef} tone="error" role="alert">
          {error}
          <ReportIssueLink />
        </Notice>
      )}
      <p className="text-xs text-ink-muted">
        Keep Pipeline open. Interrupted jobs do not restart automatically.
      </p>
      <details className="text-xs text-ink-muted">
        <summary>Queue details</summary>
        <p>
          Up to two jobs run at once, one per project. Files used by waiting or
          running jobs stay locked until the job ends.
        </p>
      </details>
      <div className="max-h-64 space-y-2 overflow-auto">
        {jobs.map((j) => (
          <div
            key={j.execution.id}
            className="flex flex-wrap items-center gap-2 border-b py-2 text-xs"
            onContextMenu={menu.onContextMenu(j)}
          >
            <button
              className="min-w-0 flex-1 truncate text-left"
              onClick={() => setSelected(j.execution.id)}
              onKeyDown={(event) => menu.onMenuKey(j, event)}
            >
              {j.execution.command.join(" ")}
            </button>
            <span>
              {j.state === "unknown" ? "Outcome unknown" : plainLabel(j.state)}
              {dismissed(j) ? " (dismissed)" : ""} · {OWNER_LABELS[j.owner]} ·{" "}
              {j.durationSeconds ?? 0}s
            </span>
            {stoppable(j) && (
              <Button size="sm" onClick={() => stop(j)}>
                Stop job
              </Button>
            )}
            {j.state === "cancelling" && (
              <span>
                {j.execution.adapter === "stata" &&
                stataUsesLauncher(j.execution.command)
                  ? "Allowing the Stata launcher to exit (up to 30s)"
                  : "Stopping…"}
              </span>
            )}
            {j.canReconcile && (
              <Button size="sm" onClick={() => reconcile(j)}>
                Record outputs
              </Button>
            )}
            {dismissable(j) && (
              <Button
                size="sm"
                onClick={() => dismiss(j)}
                aria-label={`Dismiss unknown outcome of ${j.execution.command.join(" ")}`}
              >
                Dismiss
              </Button>
            )}
            {dismissable(j) && (
              <p className="w-full text-warning">
                {j.canReconcile
                  ? "This job finished, but Pipeline couldn’t record its result. Choose Record outputs to save it, or dismiss it."
                  : "Pipeline closed or lost track of this job before it finished, so its result is unknown and it will not run again. Check its outputs before relying on them, then dismiss it."}
              </p>
            )}
            {failureReasons(j.execution).length > 0 && (
              <ul
                aria-label="Why this run failed"
                className="w-full list-disc pl-4 text-danger"
              >
                {failureReasons(j.execution).map((reason) => (
                  <li key={reason}>{reason}</li>
                ))}
              </ul>
            )}
            {j.execution.inputManifest.snapshotConsistency ===
              "captured_inputs_verified" && (
              <div className="w-full space-y-1 text-ink-muted">
                <p>Listed inputs checked · Uses your computer’s permissions</p>
                <Inspect
                  label="Run details and saved inputs"
                  value={{
                    executionId: j.execution.id,
                    planId: j.execution.inputManifest.planId,
                    workingDirectory: j.execution.cwd,
                    inputs: j.execution.inputManifest,
                    outputs: j.execution.outputManifest,
                    validation: j.execution.validation,
                  }}
                />
              </div>
            )}
            {staleOutputs(j).length > 0 &&
              failureReasons(j.execution).length === 0 && (
                <p className="w-full text-warning">
                  The command finished without rewriting{" "}
                  {staleOutputs(j).join(", ")}, so Pipeline can’t confirm{" "}
                  {staleOutputs(j).length > 1 ? "they match" : "it matches"} the
                  current inputs. Delete the old output and run this again.
                </p>
              )}
            {j.execution.validation.stataCleanupRequired === true && (
              <p role="alert" className="w-full text-danger">
                {STATA_CLEANUP_NOTICE}
              </p>
            )}
          </div>
        ))}
      </div>
      <ContextMenu menu={menu} label="Job actions">
        {menu.target && (
          <JobMenuItems
            job={menu.target}
            onShowLog={setSelected}
            onStop={stop}
            onReconcile={reconcile}
            onDismiss={dismiss}
          />
        )}
      </ContextMenu>
      {selected && (
        <>
          <JobLog
            workspaceId={workspaceId}
            executionId={selected}
            job={jobs.find((j) => j.execution.id === selected)}
            live={visible && open}
            onError={setError}
          />
          <Inspect
            value={jobs.find((j) => j.execution.id === selected)}
            label="Run details"
          />
        </>
      )}
    </details>
  );
}
