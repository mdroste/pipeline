import { useEffect, useRef, useState } from "react";
import { studioClient, type JobStatus } from "../../lib/studioClient";
import { executionClient } from "../../lib/workbench/executionClient";
import {
  STATA_CLEANUP_NOTICE,
  stataUsesLauncher,
} from "../../lib/workbench/toolchains";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { copyText } from "../../lib/clipboard";
import { MenuGroups, MenuItem } from "../../ui/Menu";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { formatDuration, plural } from "../../lib/format";
import { dateTimeLabel } from "../../lib/time";
import { runOutcomeLabel } from "../../lib/workStatus";
import { Button, Fact, Facts, Fold, Notice } from "../../ui";
import { CopyDetails, manifestPaths, useRevealOnError } from "./shared";
import { useStudioAction } from "./useStudioAction";
import JobLog, { ACTIVE_JOB_STATES, failureReasons } from "./JobLog";

const ACTIVE_POLL_MS = 1500;
const RUNNING_POLL_MS = 5000;
const IDLE_POLL_MS = 10_000;
const OWNER_LABELS: Record<JobStatus["owner"], string> = {
  turn: "Conversation",
  detached: "Background job",
  unknown: "Unknown source",
};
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
/** Where a job ran, when, and on what. The saved record has the rest. */
function JobDetails({ job }: { job: JobStatus }) {
  const { execution } = job;
  const inputs = manifestPaths(execution.inputManifest);
  const outputs = manifestPaths({
    files: execution.outputManifest.artifacts,
  });
  return (
    <Fold title="Run details">
      <Facts>
        <Fact label="Folder">{execution.cwd}</Fact>
        {execution.startedAt && (
          <Fact label="Started">{dateTimeLabel(execution.startedAt)}</Fact>
        )}
        {inputs.length > 0 && (
          <Fact label={plural(inputs.length, "input")}>
            {inputs.join(", ")}
          </Fact>
        )}
        {outputs.length > 0 && (
          <Fact label={plural(outputs.length, "output")}>
            {outputs.join(", ")}
          </Fact>
        )}
      </Facts>
      <CopyDetails value={job} />
    </Fold>
  );
}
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
  const { error, run, setError } = useStudioAction();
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
  const waiting = active.filter((j) => j.state === "queued").length;
  const running = active.length - waiting;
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
  const shown = jobs.find((j) => j.execution.id === selected);
  return (
    <Fold
      variant="row"
      className="shrink-0 px-3"
      title="Jobs"
      detail={[
        running > 0 && `${running} running`,
        waiting > 0 && `${waiting} waiting`,
      ]
        .filter(Boolean)
        .join(" · ")}
      open={open}
      onToggle={setOpen}
    >
      <div className="space-y-2">
        {error && (
          <Notice ref={errorRef} tone="error" role="alert">
            {error}
          </Notice>
        )}
        {active.length > 0 && (
          <p className="text-ui-meta text-ink-muted">
            Keep Pipeline open. Interrupted jobs do not restart automatically.
          </p>
        )}
        <div className="max-h-64 space-y-2 overflow-auto">
          {jobs.map((j) => (
            <div
              key={j.execution.id}
              className="flex flex-wrap items-center gap-2 border-b py-2 text-ui-meta"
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
                {runOutcomeLabel(j.state)}
                {dismissed(j) ? " (dismissed)" : ""} · {OWNER_LABELS[j.owner]} ·{" "}
                {formatDuration(j.durationSeconds ?? 0)}
              </span>
              {stoppable(j) && (
                <Button size="sm" onClick={() => stop(j)}>
                  Stop job
                </Button>
              )}
              {j.state === "cancelling" &&
                j.execution.adapter === "stata" &&
                stataUsesLauncher(j.execution.command) && (
                  <span>Allowing the Stata launcher to exit (up to 30s)</span>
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
                <Notice tone="warning" variant="inline" className="w-full">
                  {j.canReconcile
                    ? "This job finished, but Pipeline couldn’t record its result. Choose Record outputs to save it, or dismiss it."
                    : "Pipeline closed or lost track of this job before it finished, so its result is unknown and it will not run again. Check its outputs before relying on them, then dismiss it."}
                </Notice>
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
                <p className="w-full text-ink-muted">
                  Listed inputs checked · Uses your computer’s permissions
                </p>
              )}
              {staleOutputs(j).length > 0 &&
                failureReasons(j.execution).length === 0 && (
                  <Notice tone="warning" variant="inline" className="w-full">
                    The command finished without rewriting{" "}
                    {staleOutputs(j).join(", ")}, so Pipeline can’t confirm{" "}
                    {staleOutputs(j).length > 1 ? "they match" : "it matches"}{" "}
                    the current inputs. Delete the old output and run this
                    again.
                  </Notice>
                )}
              {j.execution.validation.stataCleanupRequired === true && (
                <Notice
                  tone="error"
                  variant="inline"
                  role="alert"
                  className="w-full"
                >
                  {STATA_CLEANUP_NOTICE}
                </Notice>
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
              job={shown}
              live={visible && open}
              onError={setError}
            />
            {shown && <JobDetails job={shown} />}
          </>
        )}
      </div>
    </Fold>
  );
}
