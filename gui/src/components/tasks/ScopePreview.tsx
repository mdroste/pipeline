import useLoaded from "../../hooks/useLoaded";
import { Fragment } from "react";
import { ChainPreview, ReviewEstimate } from "./Budget";
import { fileName } from "../../lib/format";
import { taskClient } from "../../lib/taskClient";
import { connections } from "../../lib/connections";
import { reviewConnectionLabel } from "../../lib/connections";
import type { EventMatch, Json, TaskRun, Trigger } from "../../lib/taskTypes";
import Button from "../../ui/Button";
import { flattenSteps } from "./language";
import {
  describeTrigger,
  eventDescription,
  localZone,
  scheduledTime,
  zoneLabel,
} from "./schedulePresentation";

const object = (v: Json | undefined) =>
  v && typeof v === "object" && !Array.isArray(v) ? v : null;

/** The prepared command profile covers shell writes and command network
 * access. It doesn't describe the conversation's other tools. */
function commandAccess(profile?: string) {
  switch (profile) {
    case "workbench-edit-network":
      return "Can edit files and use the network";
    case "workbench-edit":
    case "discovery-edit":
      return "Can edit files · No network";
    case "workbench-inspect-network":
      return "Read only · Network allowed";
    case "workbench-inspect":
    case "discovery-inspect":
      return "Read only · No network";
    default:
      return null;
  }
}

/** What a prepared automation will do, where, and when. The detail pane
 * shows it for a draft; setup's review screen shows it before Start. */
export default function ScopePreview({
  run,
  background,
  onBackgroundSetup,
  heading = true,
}: {
  run: TaskRun;
  background: boolean | null;
  onBackgroundSetup?: () => void;
  /** Off on the review screen, which has its own heading. */
  heading?: boolean;
}) {
  const { sessionId, conversationTitle } = run.scope;
  // The names are only read for a run saved without them.
  const { value: sessions } = useLoaded(
    sessionId && !conversationTitle ? sessionId : null,
    () => taskClient.sessions(),
  );
  const session = sessions?.find((item) => item.id === sessionId);
  const steps = flattenSteps(run.chain.steps);
  const access = steps.some((step) => step.kind === "workspace")
    ? commandAccess(run.scope.permissionProfile)
    : null;
  const inputs = Object.entries(run.inputs).filter(
    ([name]) => name !== "__trigger" && name !== "__afterFailure",
  );
  const files = steps.flatMap((step) =>
    step.kind === "snapshot" &&
    step.input.kind === "literal" &&
    typeof object(step.input.value)?.path === "string"
      ? [String(object(step.input.value)!.path)]
      : [],
  );
  const outputs = [
    ...new Set(
      steps.flatMap((step) =>
        step.kind === "snapshot"
          ? [step.filename]
          : step.kind === "review"
            ? ["Review report and findings"]
            : step.kind === "workspace"
              ? ["Assistant reply in the conversation"]
              : [],
      ),
    ),
  ];
  const trigger = object(run.inputs.__trigger);
  const repeat = trigger?.kind === "calendar" || trigger?.kind === "interval";
  const hasReview =
    steps.some((step) => step.kind === "review") ||
    Object.keys(run.scope.profiles).length > 0;
  const timezone =
    trigger?.kind === "calendar" && typeof trigger.timezone === "string"
      ? trigger.timezone
      : localZone();
  return (
    <div className="task-scope">
      {heading && <h3>Ready to start</h3>}
      <dl>
        <dt>Conversation</dt>
        <dd>
          {run.scope.conversationTitle ||
            session?.title ||
            (run.scope.sessionId
              ? "Saved conversation"
              : "No conversation steps")}
        </dd>
        <dt>Project</dt>
        <dd>
          {run.scope.projectName || session?.workspaceName || "No project"}
        </dd>
        <dt>Folder</dt>
        <dd>{run.scope.runtimeRoot || "Automation files and results"}</dd>
        {access && (
          <>
            <dt>Command access</dt>
            <dd>{access}</dd>
          </>
        )}
        {!!inputs.length && (
          <>
            <dt>Named inputs</dt>
            <dd
              className="max-h-32 overflow-auto whitespace-pre-wrap"
              tabIndex={0}
            >
              {inputs.map(([name, value]) => (
                <div key={name}>
                  <strong>{name}</strong>{" "}
                  {typeof value === "string" ? value : JSON.stringify(value)}
                </div>
              ))}
            </dd>
          </>
        )}
        {!!files.length && (
          <>
            <dt>Input files</dt>
            <dd>
              {files.map((file) => (
                <div key={file}>
                  <strong>{fileName(file)}</strong>
                  <br />
                  {file}
                </div>
              ))}
            </dd>
          </>
        )}
        {hasReview && (
          <>
            <dt>Workflows</dt>
            <dd>
              {Object.values(run.scope.profiles)
                .map((profile) => profile.profileName)
                .join(", ") || "None"}
            </dd>
          </>
        )}
        {!!run.scope.connectionId && (
          <>
            <dt>Assistant connection</dt>
            <dd>
              {connections.find((c) => c.id === run.scope.connectionId)
                ?.label || run.scope.connectionId}
            </dd>
          </>
        )}
        {steps
          .filter((step) => step.kind === "workspace" && step.model)
          .map((step) => (
            <Fragment key={step.id}>
              <dt>{step.label} model</dt>
              <dd>{step.kind === "workspace" && step.model}</dd>
            </Fragment>
          ))}
        {!!outputs.length && (
          <>
            <dt>Expected output</dt>
            <dd>{outputs.join(" · ")}</dd>
          </>
        )}
        {repeat && (
          <>
            <dt>Repeats</dt>
            <dd>
              {describeTrigger(
                trigger as unknown as Trigger,
                run.scope.projectName || session?.workspaceName,
              )}
            </dd>
          </>
        )}
        {run.inputs.__afterFailure === "continue" && (
          <>
            <dt>If a run fails</dt>
            <dd>The next run starts anyway</dd>
          </>
        )}
        <dt>Limits</dt>
        <dd>
          {run.chain.limits.maxActions} actions ·{" "}
          {run.chain.limits.actionTimeoutSecs / 60} minutes per action ·{" "}
          {run.chain.limits.deadlineHours} hour deadline
        </dd>
      </dl>
      <ChainPreview chain={run.chain} />
      {Object.keys(run.scope.profiles).map((id) => (
        <ReviewEstimate key={id} profile={id} taskId={run.id} />
      ))}
      {Object.entries(run.scope.reviewModels ?? {}).map(([id, entries]) => (
        <div key={id}>
          <h4>
            {run.scope.profiles[id]?.profileName || "Review"} · Models and
            connections
          </h4>
          <ul>
            {entries.map((entry, i) => (
              <li key={i}>
                {entry.step_labels.join(", ") || entry.label}:{" "}
                {reviewConnectionLabel(entry.provider, entry.transport)} ·{" "}
                {entry.model.mode === "pinned"
                  ? entry.model.model
                  : "Automatic at launch"}
                {entry.note ? ` · ${entry.note}` : ""}
              </li>
            ))}
          </ul>
        </div>
      ))}
      {hasReview && (
        <p className="task-muted">
          Reviews use this automation’s saved workflows and model settings, with
          the account signed in at run time.
        </p>
      )}
      <section aria-label="Where and when this runs" className="task-readiness">
        <h4>Runs on this computer</h4>
        <p>Keep this computer awake and connected while the automation runs.</p>
        <p>
          Background mode:{" "}
          <strong>
            {background === null ? "Couldn't check" : background ? "On" : "Off"}
          </strong>
          .{" "}
          {background
            ? "You can close the window. Keep Pipeline running in the tray."
            : "Keep the Pipeline window open."}
        </p>
        {background !== true && onBackgroundSetup && (
          <Button size="sm" onClick={onBackgroundSetup}>
            Set up background running
          </Button>
        )}
        {trigger?.kind === "event" && object(trigger.on) ? (
          <>
            <p>
              <strong>Runs:</strong>{" "}
              {eventDescription(
                trigger.on as unknown as EventMatch,
                run.scope.projectName || session?.workspaceName,
              )}
            </p>
            <p className="task-muted">
              Runs never overlap. Each run starts a separate conversation.
            </p>
          </>
        ) : trigger?.kind === "now" ? (
          <p>
            Starts when you choose{" "}
            <strong>{heading ? "Start" : "Start automation"}</strong>.
          </p>
        ) : (
          <>
            <p>
              <strong>Next run</strong> {scheduledTime(run.dueAt, timezone)} ·{" "}
              {zoneLabel(timezone, run.dueAt ?? undefined)}
            </p>
            {repeat && (
              <p className="task-muted">
                Missed runs combine into one when Pipeline resumes. Runs never
                overlap. Each scheduled run starts a separate conversation.
              </p>
            )}
          </>
        )}
      </section>
    </div>
  );
}
