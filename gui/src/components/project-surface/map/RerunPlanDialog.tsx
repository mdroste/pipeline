import CommandReview, { rememberApproval } from "../../CommandReview";
// Bring N up to date: the scripts that would bring the tables and figures that
// are behind up to date, in order, each with the exact command it runs. Nothing
// runs until the researcher reviews the plan and presses Run; commands not
// yet authorized are authorized by that same press, as Play would ask.

import { useEffect, useRef, useState } from "react";
import "./ProjectTools.css";
import type { FileLocation } from "../../../lib/fileLinks";
import { projectClient } from "../../../lib/projectClient";
import { profileFor } from "../../../lib/analysisSetup";
import { folderClient, splitFolderPath } from "../../../lib/projectFolders";
import type { HostExecutionPreview } from "../../../lib/projectTypes";
import { plural } from "../../../lib/format";
import { exhibitList } from "../../../lib/project-map/catchup";
import { isBehind } from "../../../lib/project-map/derive";
import {
  duration,
  rerunPlan,
  type RerunPlan,
} from "../../../lib/project-map/rerun";
import type { ProjectMap } from "../../../lib/project-map/types";
import { executionClient } from "../../../lib/workbench/executionClient";
import type {
  ExecutionProfile,
  ResearchExecution,
} from "../../../lib/workbench/executionTypes";
import { couldnt, workbenchErrorMessage } from "../../../lib/workbenchError";
import OverviewDialog from "../OverviewDialog";
import Button from "../../../ui/Button";
import EmptyState from "../../../ui/EmptyState";
import Notice from "../../../ui/Notice";
import Spinner from "../../../ui/Spinner";
import WorkStatus from "../../../ui/WorkStatus";

type StepState = "waiting" | "running" | "completed" | "failed" | "skipped";
interface Step {
  script: string;
  reason: string;
  lastSeconds: number | null;
  /** The project, or the further folder the script is in. */
  owner: string;
  profile: ExecutionProfile | null;
  preview: HostExecutionPreview | null;
  /** Its inputs that scripts earlier in the plan write, and those scripts'
   * places in the plan. */
  writtenFirst: { path: string; steps: number[] }[];
  state: StepState;
  runId?: string;
}
const ENDED: ReadonlySet<ResearchExecution["outcome"]> = new Set([
  "completed",
  "failed",
  "interrupted",
  "timed_out",
  "outcome_unknown",
]);
const POLL_MS = 1500;
const STATE_TEXT: Record<StepState, string> = {
  waiting: "",
  running: "Running…",
  completed: "Finished",
  failed: "Did not finish",
  skipped: "Not run",
};

/** Where in the project a profile's own file names start. */
function folderOf(profile: ExecutionProfile) {
  const script = profile.entrypoint ?? "";
  const named = profile.argv?.find(
    (arg) => script === arg || script.endsWith(`/${arg}`),
  );
  return named ? script.slice(0, script.length - named.length) : "";
}
const projectPaths = (profile: ExecutionProfile, files: string[] = []) =>
  files.map((file) => folderOf(profile) + file.replaceAll("\\", "/"));

const pause = (ms: number) => new Promise((done) => setTimeout(done, ms));

export default function RerunPlanDialog({
  workspaceId,
  map,
  open,
  onClose,
  onOpenFile,
  onFinished,
}: {
  workspaceId: string;
  map: ProjectMap;
  open: boolean;
  onClose: () => void;
  onOpenFile: (location: FileLocation) => void;
  /** Called after the last step ends, so the map is read again. */
  onFinished: () => void;
}) {
  // Undefined until this opening's plan is read; null when nothing is behind.
  const [plan, setPlan] = useState<RerunPlan | null>();
  const [steps, setSteps] = useState<Step[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [running, setRunning] = useState(false);
  const stopping = useRef(false);
  // The plan is made from the map as it is when the dialog opens. The map read
  // after the run must not replace the steps and their results.
  const latest = useRef(map);
  latest.current = map;

  useEffect(() => {
    if (!open || running) return;
    let live = true;
    const source = latest.current;
    setPlan(undefined);
    setSteps([]);
    setError(null);
    void Promise.all([
      folderClient.list(workspaceId).catch(() => []),
      executionClient.listExecutions(workspaceId),
    ])
      .then(async ([folders, executions]) => {
        const next = rerunPlan(source, executions);
        // A script's run settings are kept with the folder it is in.
        const settings = new Map<
          string,
          ReturnType<typeof executionClient.listExecutionProfiles>
        >();
        const writers = new Map<string, number[]>();
        const wrote = (file: string, step: number) =>
          writers.set(file, [...(writers.get(file) ?? []), step]);
        const place = (script: string) => {
          const { folder, path } = splitFolderPath(script, folders);
          return { owner: folder?.id ?? workspaceId, path };
        };
        const chosen = [];
        for (const [position, step] of (next?.steps ?? []).entries()) {
          const { owner, path } = place(step.script);
          if (!settings.has(owner))
            settings.set(owner, executionClient.listExecutionProfiles(owner));
          const profile = profileFor(await settings.get(owner)!, path);
          const inputs = profile ? projectPaths(profile, profile.inputs) : [];
          // Never the script itself: a rewritten script needs a new review.
          const writtenFirst = (profile?.inputs ?? []).flatMap(
            (input, index) => {
              const steps = writers.get(`${owner}:${inputs[index]}`);
              return steps && inputs[index] !== path
                ? [{ path: input, steps }]
                : [];
            },
          );
          chosen.push({ ...step, owner, profile, writtenFirst });
          // What later scripts may find changed: the outputs this run lists,
          // and the files its code writes.
          if (profile)
            for (const file of projectPaths(profile, profile.outputs))
              wrote(`${owner}:${file}`, position);
          for (const link of source.scripts.find(
            (script) => script.path === step.script,
          )?.writes ?? []) {
            const file = place(link.path);
            wrote(`${file.owner}:${file.path}`, position);
          }
        }
        const found = await Promise.all(
          chosen.map(async (step) => {
            const preview = step.profile
              ? await projectClient
                  .previewExecution(
                    step.profile.id,
                    step.writtenFirst.map((input) => input.path),
                  )
                  .catch(() => null)
              : null;
            if (preview) rememberApproval(preview);
            return { ...step, preview, state: "waiting" as const };
          }),
        );
        if (!live) return;
        setPlan(next);
        setSteps(found);
      })
      .catch(
        (cause: unknown) =>
          live && setError(couldnt("read what would run", cause)),
      );
    return () => {
      live = false;
    };
    // Read again each time the dialog opens, not while it runs.
  }, [open, workspaceId]);

  const needsSetup = steps.filter((step) => !step.profile);
  const untested = steps.filter(
    (step) => step.profile && step.profile.testStatus !== "passed",
  );
  const unauthorized = steps.filter(
    (step) => step.preview && !step.preview.authorized,
  );
  const ready =
    Boolean(plan?.ordered) &&
    steps.length > 0 &&
    !needsSetup.length &&
    !untested.length &&
    steps.every((step) => step.preview);
  const done =
    steps.length > 0 &&
    steps.every((step) => step.state !== "waiting" && step.state !== "running");

  const update = (index: number, patch: Partial<Step>) =>
    setSteps((current) =>
      current.map((step, at) => (at === index ? { ...step, ...patch } : step)),
    );

  const run = async () => {
    setRunning(true);
    setError(null);
    stopping.current = false;
    let failed = false;
    const runIds: string[] = [];
    for (const [index, step] of steps.entries()) {
      if (failed || stopping.current) {
        update(index, { state: "skipped" });
        continue;
      }
      try {
        // Earlier scripts may have written its inputs since the plan was
        // reviewed. Approving the plan covers that, and nothing else.
        rememberApproval(
          await projectClient.authorizePlannedExecution(
            step.preview!,
            step.writtenFirst.map(({ path, steps }) => ({
              path,
              writtenBy: steps.flatMap((at) => runIds[at] ?? []),
            })),
          ),
        );
        const started = await executionClient.runExecution({
          profileId: step.profile!.id,
          sessionId: null,
          testOnly: false,
          operationId: `rerun-${crypto.randomUUID()}`,
        });
        runIds[index] = started.id;
        update(index, { state: "running", runId: started.id });
        let outcome = started.outcome;
        while (!ENDED.has(outcome)) {
          await pause(POLL_MS);
          const runs = await executionClient.listExecutions(step.owner);
          outcome =
            runs.find((item) => item.id === started.id)?.outcome ?? outcome;
        }
        failed = outcome !== "completed";
        update(index, { state: failed ? "failed" : "completed" });
      } catch (cause) {
        failed = true;
        update(index, { state: "failed" });
        setError(
          `Couldn’t run ${step.script}. ` + workbenchErrorMessage(cause),
        );
      }
    }
    setRunning(false);
    onFinished();
  };

  const count = plan?.exhibits.length ?? map.exhibits.filter(isBehind).length;
  return (
    <OverviewDialog
      title={`Bring ${plural(count, "table or figure", "tables and figures")} up to date`}
      open={open}
      onClose={onClose}
      error={error}
      onDismissError={() => setError(null)}
      // Not `busy`: that would disable Stop with the rest of the dialog.
      footer={
        plan &&
        (running ? (
          <Button
            onClick={() => {
              stopping.current = true;
            }}
          >
            Stop after this script
          </Button>
        ) : done ? (
          <Button onClick={onClose}>Close</Button>
        ) : (
          <>
            {unauthorized.length > 0 && (
              <p className="mr-auto min-w-0 flex-1 basis-64 text-ui-label">
                {unauthorized.length === steps.length
                  ? "None of these commands has been"
                  : `${plural(unauthorized.length, "of these commands has", "of these commands have")} not been`}{" "}
                approved on this computer. Running the plan approves{" "}
                {unauthorized.length === 1 ? "it" : "them"} as shown.
              </p>
            )}
            <Button onClick={onClose}>Cancel</Button>
            <Button
              variant="primary"
              disabled={!ready}
              onClick={() => void run()}
            >
              {unauthorized.length ? "Allow and run" : "Run"}{" "}
              {plural(steps.length, "script")}
            </Button>
          </>
        ))
      }
    >
      {plan === undefined ? (
        !error && <Spinner label="Reading what would run…" />
      ) : plan === null ? (
        <EmptyState
          title="Nothing to run."
          description="Every table and figure is up to date with its code and data."
        />
      ) : (
        <div className="rerun-plan">
          <p>
            {exhibitList(plan.exhibits)}{" "}
            {plan.exhibits.length === 1 ? "is" : "are"} older than the code or
            data behind {plan.exhibits.length === 1 ? "it" : "them"}.{" "}
            {plan.steps.length
              ? `Running ${plan.steps.length === 1 ? "this script" : `these ${plan.steps.length} scripts`} would write ${plan.exhibits.length === 1 ? "it" : "them"} again. ${plan.basis}`
              : plan.basis}
          </p>
          {!plan.ordered && plan.steps.length > 1 && (
            <Notice variant="inline" tone="warning">
              Pipeline won’t choose an order for you. Run the scripts from their
              own files, or set the main script that runs them.
            </Notice>
          )}
          <ol aria-busy={running}>
            {steps.map((step) => (
              <li key={step.script}>
                <div>
                  <button
                    type="button"
                    className="map-mono map-path"
                    disabled={running}
                    onClick={() => onOpenFile({ path: step.script })}
                  >
                    {step.script}
                  </button>
                  <small>
                    {step.reason} · {duration(step.lastSeconds)}
                  </small>
                </div>
                {step.preview ? (
                  <CommandReview
                    target={`Rerun · ${step.profile?.name || step.script}`}
                    preview={step.preview}
                    timeout={step.profile?.timeoutSeconds}
                  />
                ) : (
                  <Notice variant="inline" tone="warning">
                    {step.profile
                      ? "Couldn’t read its command."
                      : "No run is set up for it. Open the script and use Run settings… to set one up."}
                  </Notice>
                )}
                {step.profile && step.profile.testStatus !== "passed" && (
                  <Notice variant="inline" tone="warning">
                    Its run has not passed a test. Press Play in the script once
                    to test it.
                  </Notice>
                )}
                {step.state !== "waiting" && (
                  <WorkStatus
                    state={step.state}
                    label={STATE_TEXT[step.state]}
                  />
                )}
              </li>
            ))}
          </ol>
        </div>
      )}
    </OverviewDialog>
  );
}
