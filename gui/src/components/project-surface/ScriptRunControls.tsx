import CommandReview, { rememberApproval } from "../CommandReview";
// The primary Run action runs the script with its
// saved run profile; a profile whose test has not passed runs its test first.
// Host execution stays behind its review: whenever the command or the script
// has changed since it was last authorized, Run shows the exact command and
// runs it only once the researcher authorizes it. Run settings opens the full setup.

import { useContext, useEffect, useState } from "react";
import { comboAria, comboLabel } from "../app/shortcuts";

/** Runs the script from its editor. */
const RUN_KEYS = ["mod", "shift", "enter"];
import { ScriptContext } from "./scriptContext";
import { executionClient } from "../../lib/workbench/executionClient";
import { projectClient } from "../../lib/projectClient";
import { profileFor, scriptAdapter } from "../../lib/analysisSetup";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type {
  ExecutionProfile,
  ResearchExecution,
} from "../../lib/workbench/executionTypes";
import type { HostExecutionPreview } from "../../lib/projectTypes";
import { notify } from "../DialogService";
import { Icon } from "../../ui/icons";
import { Button } from "../../ui";
import ScriptRunMenu, {
  type ExecuteScript,
} from "../file-workspace/ScriptRunMenu";
import OverviewDialog from "./OverviewDialog";

const ACTIVE: ReadonlySet<ResearchExecution["outcome"]> = new Set([
  "queued",
  "running",
]);
const LABELS: Record<ResearchExecution["outcome"], string> = {
  queued: "Queued…",
  running: "Running…",
  completed: "Completed",
  failed: "Failed",
  interrupted: "Stopped",
  timed_out: "Timed out",
  outcome_unknown: "Outcome unknown",
};
const POLL_MS = 1000;

/** The newest run of a profile. */
function latestRun(runs: ResearchExecution[], profileId: string) {
  return (
    runs
      .filter((run) => run.profileId === profileId)
      .sort((a, b) => b.createdAt.localeCompare(a.createdAt))[0] ?? null
  );
}

export default function ScriptRunControls({
  workspaceId,
  path,
  dirty,
  save,
  execute,
  onSetup,
  onShowRun,
}: {
  workspaceId: string;
  path: string;
  /** Run the saved profile only after a successful save. */
  dirty: boolean;
  save?: () => Promise<boolean | undefined>;
  execute?: ExecuteScript;
  /** Opens the run setup for this script. */
  onSetup: (path: string) => void;
  /** Opens a run's output. */
  onShowRun: (path: string, runId: string) => void;
}) {
  const scripts = useContext(ScriptContext);
  const runnable = Boolean(scriptAdapter(path));
  const name = path.split("/").pop() ?? path;
  const [run, setRun] = useState<ResearchExecution | null>(null);
  const [test, setTest] = useState(false);
  const [busy, setBusy] = useState(false);
  const [review, setReview] = useState<{
    preview: HostExecutionPreview;
    profile: ExecutionProfile;
  } | null>(null);

  // The script's last run, so its outcome is still shown on coming back.
  useEffect(() => {
    if (!runnable) return;
    let live = true;
    void Promise.all([
      executionClient.listExecutionProfiles(workspaceId),
      executionClient.listExecutions(workspaceId),
    ])
      .then(([profiles, runs]) => {
        const profile = profileFor(profiles, path);
        if (live) setRun(profile ? latestRun(runs, profile.id) : null);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [runnable, workspaceId, path]);

  // Follow a run until it ends.
  const running = run !== null && ACTIVE.has(run.outcome);
  const runId = run?.id;
  useEffect(() => {
    if (!running || !runId) return;
    let live = true;
    let pending = false;
    const timer = setInterval(() => {
      if (pending || document.visibilityState === "hidden") return;
      pending = true;
      void executionClient
        .executionSummary(workspaceId, runId)
        .then((next) => {
          if (live && next) setRun(next);
        })
        .catch(() => undefined)
        .finally(() => {
          pending = false;
        });
    }, POLL_MS);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [running, runId, workspaceId]);

  if (!runnable) return null;

  const attempt = async (lead: string, step: () => Promise<void>) => {
    setBusy(true);
    try {
      await step();
    } catch (cause) {
      notify(`${lead} ${workbenchErrorMessage(cause)}`);
    } finally {
      setBusy(false);
    }
  };
  const launch = async (profile: ExecutionProfile) => {
    if (scripts && !scripts.beforeProfile()) return;
    const testOnly = profile.testStatus !== "passed";
    setTest(testOnly);
    const started = await executionClient.runExecution({
      profileId: profile.id,
      sessionId: null,
      testOnly,
      operationId: `play-${crypto.randomUUID()}`,
    });
    setRun(started);
    onShowRun(path, started.id);
  };
  const play = () =>
    attempt(`Couldn't run ${name}.`, async () => {
      if (dirty && !(await save?.())) return;
      const profile = profileFor(
        await executionClient.listExecutionProfiles(workspaceId),
        path,
      );
      if (!profile) {
        notify(`Set up how to run ${name}, then press Run.`, "info");
        onSetup(path);
        return;
      }
      const preview = await projectClient.previewExecution(profile.id);
      rememberApproval(preview);
      if (preview.authorized) await launch(profile);
      else setReview({ preview, profile });
    });
  const authorize = () => {
    const pending = review;
    if (!pending || dirty || busy) return;
    setReview(null);
    void attempt(`Couldn't run ${name}.`, async () => {
      rememberApproval(
        await projectClient.authorizeExecution(
          pending.profile.id,
          pending.preview.fingerprint,
        ),
      );
      await launch(pending.profile);
    });
  };
  const stop = () =>
    attempt(`Couldn't stop ${name}.`, async () => {
      if (run) await executionClient.cancelExecution(run.id);
    });

  const action = running ? "Stop" : dirty && save ? "Save and run" : "Run";
  const label = action === "Save and run" ? action : `${action} ${name}`;
  const status = run && `${test ? "Test: " : ""}${LABELS[run.outcome]}`;
  return (
    <>
      {run && (
        <Button
          size="sm"
          variant="quiet"
          aria-label={status ?? undefined}
          tooltip={`${status} · Show this run's output`}
          className="file-run-status"
          data-outcome={run.outcome}
          onClick={() => onShowRun(path, run.id)}
        >
          <span>{status}</span>
          <Icon
            size="sm"
            name={
              running
                ? "clock"
                : run.outcome === "completed"
                  ? "check"
                  : run.outcome === "interrupted"
                    ? "stop"
                    : "warning"
            }
          />
        </Button>
      )}
      <div
        className="file-run-controls"
        role="group"
        aria-label={`Run ${path}`}
      >
        <Button
          size="sm"
          variant={running ? "danger" : "default"}
          tooltip={
            running ? label : `${action} ${path} (${comboLabel(RUN_KEYS)})`
          }
          tooltipSide="bottom"
          aria-label={label}
          aria-keyshortcuts={running ? undefined : comboAria(RUN_KEYS)}
          data-play-script={running ? undefined : ""}
          disabled={busy || (!running && dirty && !save)}
          onClick={() => void (running ? stop() : play())}
        >
          <Icon
            name={running ? "stop" : "play"}
            size="sm"
            className="file-run-symbol"
          />
          {action}
        </Button>
        <ScriptRunMenu
          execute={execute}
          busy={scripts?.busy}
          dirty={dirty}
          onSetup={() => onSetup(path)}
        />
      </div>
      <OverviewDialog
        title="Review command before running"
        open={review !== null}
        onClose={() => setReview(null)}
      >
        {review && (
          <div className="space-y-2 text-xs">
            <CommandReview
              preview={review.preview}
              target={`${review.profile.testStatus === "passed" ? "Run" : "Test"} · ${path}`}
              timeout={review.profile.timeoutSeconds}
            />
            <div className="flex justify-end gap-2">
              <Button onClick={() => setReview(null)}>Cancel</Button>
              <Button
                variant="primary"
                disabled={dirty || busy}
                onClick={authorize}
              >
                Authorize this command and{" "}
                {review.profile.testStatus === "passed" ? "run" : "test"}
              </Button>
            </div>
          </div>
        )}
      </OverviewDialog>
    </>
  );
}
