import useLoaded from "../../hooks/useLoaded";
import {
  actionLimitWarnings,
  expectedActions,
  groupLimits,
  ReviewEstimate,
} from "./Budget";
import { allowanceText, limitFacts } from "./limits";
import { ACCESS_LEVELS } from "../../lib/assistantAccess";
import { fileName, plural } from "../../lib/format";
import { taskClient } from "../../lib/taskClient";
import { connections } from "../../lib/connections";
import { reviewConnectionLabel } from "../../lib/connections";
import type { EventMatch, Json, TaskRun, Trigger } from "../../lib/taskTypes";
import Fold from "../../ui/Fold";
import { Fact, Facts } from "../../ui/Facts";
import Notice from "../../ui/Notice";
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
      return `${ACCESS_LEVELS.read} · Network allowed`;
    case "workbench-inspect":
    case "discovery-inspect":
      return `${ACCESS_LEVELS.read} · No network`;
    default:
      return null;
  }
}

/** The time an action gets unless its definition says otherwise. Setup has no
 * field for it, so only another value is worth a row. */
export const USUAL_ACTION_SECONDS = 7200;

/** What a prepared automation will do, where, and when. The detail pane
 * shows it for a draft; the setup check shows it before Start automation. */
export default function ScopePreview({ run }: { run: TaskRun }) {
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
  const { limits } = run.chain;
  const [low, high] = expectedActions(run.chain);
  const groups = groupLimits(run.chain);
  const reviewModels = Object.entries(run.scope.reviewModels ?? {});
  return (
    <div className="task-scope">
      <Facts>
        <Fact label="Conversation">
          {run.scope.conversationTitle ||
            session?.title ||
            (run.scope.sessionId
              ? "Saved conversation"
              : "No conversation steps")}
        </Fact>
        <Fact label="Project">
          {run.scope.projectName || session?.workspaceName || "No project"}
        </Fact>
        <Fact label="Folder">
          {run.scope.runtimeRoot || "Automation files and results"}
        </Fact>
        {access && <Fact label="Command access">{access}</Fact>}
        {!!inputs.length && (
          <Fact label="Named inputs">
            <div
              className="max-h-32 overflow-auto whitespace-pre-wrap"
              tabIndex={0}
            >
              {inputs.map(([name, value]) => (
                <div key={name}>
                  <strong>{name}</strong>{" "}
                  {typeof value === "string" ? value : JSON.stringify(value)}
                </div>
              ))}
            </div>
          </Fact>
        )}
        {!!files.length && (
          <Fact label="Input files">
            {files.map((file) => (
              <div key={file}>
                <strong>{fileName(file)}</strong>
                <br />
                {file}
              </div>
            ))}
          </Fact>
        )}
        {hasReview && (
          <Fact label="Workflows">
            {Object.values(run.scope.profiles)
              .map((profile) => profile.profileName)
              .join(", ") || "None"}
          </Fact>
        )}
        {!!run.scope.connectionId && (
          <Fact label="Assistant connection">
            {connections.find((c) => c.id === run.scope.connectionId)?.label ||
              run.scope.connectionId}
          </Fact>
        )}
        {steps
          .filter((step) => step.kind === "workspace" && step.model)
          .map((step) => (
            <Fact key={step.id} label={`${step.label} model`}>
              {step.kind === "workspace" && step.model}
            </Fact>
          ))}
        {!!outputs.length && (
          <Fact label="Expected output">{outputs.join(" · ")}</Fact>
        )}
        {repeat && (
          <Fact label="Repeats">
            {describeTrigger(
              trigger as unknown as Trigger,
              run.scope.projectName || session?.workspaceName,
            )}
          </Fact>
        )}
        {run.inputs.__afterFailure === "continue" && (
          <Fact label="If a run fails">The next run starts anyway</Fact>
        )}
        {trigger?.kind === "event" && object(trigger.on) ? (
          <Fact label="Runs">
            {eventDescription(
              trigger.on as unknown as EventMatch,
              run.scope.projectName || session?.workspaceName,
            )}
          </Fact>
        ) : (
          trigger?.kind !== "now" && (
            <Fact label="Next run">
              {scheduledTime(run.dueAt, timezone)}
              {timezone !== localZone() &&
                ` · ${zoneLabel(timezone, run.dueAt ?? undefined)}`}
            </Fact>
          )
        )}
        <Fact label="Expected actions">
          {low === high ? low : `${low}–${high}`}
        </Fact>
        {limitFacts({
          maxActions: limits.maxActions,
          deadlineHours: limits.deadlineHours,
          maxApiCostCents: limits.maxApiCostCents,
          actionTimeoutSeconds:
            limits.actionTimeoutSecs === USUAL_ACTION_SECONDS
              ? undefined
              : limits.actionTimeoutSecs,
        }).map(([label, value]) => (
          <Fact key={label} label={label}>
            {value}
          </Fact>
        ))}
      </Facts>
      {actionLimitWarnings(run.chain).map((warning) => (
        <Notice key={warning} tone="warning" variant="inline">
          {warning}
        </Notice>
      ))}
      {Object.keys(run.scope.profiles).map((id) => (
        <ReviewEstimate key={id} profile={id} taskId={run.id} />
      ))}
      {(groups.length > 0 || reviewModels.length > 0) && (
        <Fold title="Models and group limits" className="mt-3">
          {groups.map(({ id, label, limits: group }) => (
            <p key={id}>
              {label}: up to {plural(group.maxActions, "action")} ·{" "}
              {plural(group.deadlineHours, "hour")} from the group’s start ·{" "}
              {plural(group.actionTimeoutSecs / 60, "minute")} per action
              {group.maxApiCostCents != null
                ? ` · ${allowanceText(group.maxApiCostCents)} API allowance`
                : ""}
            </p>
          ))}
          {reviewModels.map(([id, entries]) => (
            <div key={id}>
              <h4>{run.scope.profiles[id]?.profileName || "Review"}</h4>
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
        </Fold>
      )}
    </div>
  );
}
