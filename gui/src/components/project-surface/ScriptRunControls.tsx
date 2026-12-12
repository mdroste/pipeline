import CommandReview, { rememberApproval } from "../CommandReview";
// Run controls beside a project script's tabs. Play runs the script with its
// saved run profile; a profile whose test has not passed runs its test first.
// Host execution stays behind its review: whenever the command or the script
// has changed since it was last authorized, Play shows the exact command and
// runs it only once the researcher authorizes it. Run… opens the full setup.

import { useContext, useEffect, useState } from "react";
import { ScriptContext } from "./scriptContext";
import { executionClient } from "../../lib/workbench/executionClient";
import { projectClient } from "../../lib/projectClient";
import { scriptAdapter } from "../../lib/analysisSetup";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type {
  ExecutionProfile,
  ResearchExecution,
} from "../../lib/workbench/executionTypes";
import type { HostExecutionPreview } from "../../lib/projectTypes";
import { notify } from "../DialogService";
import { Icon } from "../../ui/icons";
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

/** The saved profile that runs `path`, preferring one whose test passed. */
export function profileFor(profiles: ExecutionProfile[], path: string) {
  const matching = profiles.filter((profile) => profile.entrypoint === path);
  const tested = matching.filter((profile) => profile.testStatus === "passed");
  const candidates = tested.length ? tested : matching;
  return candidates.length === 1 ? candidates[0] : null;
}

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
  onSetup,
  onShowRun,
}: {
  workspaceId: string;
  path: string;
  /** The script has unsaved changes, so neither Play nor Run… is offered. */
  dirty: boolean;
  save?: () => Promise<boolean | undefined>;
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
      if (pending) return;
      pending = true;
      void executionClient
        .listExecutions(workspaceId)
        .then((runs) => {
          const next = runs.find((r) => r.id === runId);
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

  const attempt = async (step: () => Promise<void>) => {
    setBusy(true);
    try {
      await step();
    } catch (cause) {
      notify(workbenchErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  };
  const launch = async (profile: ExecutionProfile) => {
    if (scripts && !(await scripts.beforeProfile())) return;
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
    attempt(async () => {
      if (dirty && !(await save?.())) return;
      const profile = profileFor(
        await executionClient.listExecutionProfiles(workspaceId),
        path,
      );
      if (!profile) {
        notify(`Set up how to run ${name}, then press Play.`, "info");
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
    void attempt(async () => {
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
    attempt(async () => {
      if (run) await executionClient.cancelExecution(run.id);
    });

  return (
    <>
      {running ? (
        <button
          type="button"
          className="file-play"
          data-running="true"
          aria-label={`Stop ${name}`}
          title={`Stop ${name}`}
          disabled={busy}
          onClick={() => void stop()}
        >
          <Icon name="stop" className="h-4 w-4" />
        </button>
      ) : (
        <button
          type="button"
          className="file-play"
          data-play-script={dirty ? undefined : ""}
          aria-label={`Run ${name}`}
          title={
            dirty
              ? "Save the script before running it"
              : `Run ${name} (Ctrl/⌘ Shift Enter)`
          }
          disabled={busy || dirty}
          onClick={() => void play()}
        >
          <Icon name="play" className="h-4 w-4" />
        </button>
      )}
      {dirty && save && !running && (
        <button
          className="file-action"
          data-play-script=""
          disabled={busy}
          title="Save and run (Ctrl/⌘ Shift Enter)"
          onClick={() => void play()}
        >
          Save and run
        </button>
      )}
      {run && (
        <button
          type="button"
          className="file-run-status"
          data-outcome={run.outcome}
          title="Show this run's output"
          onClick={() => onShowRun(path, run.id)}
        >
          {test ? `Test: ${LABELS[run.outcome]}` : LABELS[run.outcome]}
        </button>
      )}
      <button
        className="file-action"
        disabled={dirty}
        title={
          dirty
            ? "Save the script before preparing a run"
            : "Set up how this script runs"
        }
        onClick={() => onSetup(path)}
      >
        Run…
      </button>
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
            <div className="flex gap-2">
              <button
                type="button"
                className="ui-button ui-button--primary"
                disabled={dirty || busy}
                onClick={authorize}
              >
                Authorize this command and{" "}
                {review.profile.testStatus === "passed" ? "run" : "test"}
              </button>
              <button
                type="button"
                className="ui-button"
                onClick={() => setReview(null)}
              >
                Cancel
              </button>
            </div>
          </div>
        )}
      </OverviewDialog>
    </>
  );
}
