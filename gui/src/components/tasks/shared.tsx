import WorkStatus from "../../ui/WorkStatus";
import Button from "../../ui/Button";
import { confirmDialog } from "../DialogService";
import { type AutomationKind } from "../../lib/automationClient";
import { type Chain, type Step } from "../../lib/taskTypes";
import { router } from "../../lib/router";
import { workStatus } from "../../lib/workStatus";
import { describeStep } from "./language";

/** Every automation kind shares one status badge and vocabulary, so the
 *  list, the detail panes and the Dashboard say the same word. */
export function Status({ state }: { state: string }) {
  return <WorkStatus state={state} className="task-status" />;
}

/** Opens the page where a check that changed is approved. */
export function OpenCommands({ projectId }: { projectId: string }) {
  return (
    <Button
      size="sm"
      onClick={() =>
        void router.navigate({
          page: "workspace",
          surface: "project",
          projectId,
          destination: "execution",
        })
      }
    >
      Open Commands
    </Button>
  );
}

/** What the short status leaves out, such as "Criteria assessed as met",
 *  shown inline after the badge. */
export function StatusDetail({ state, kind }: { state: string; kind: string }) {
  const detail = workStatus(state, kind).detail;
  return detail ? <span className="task-muted"> · {detail}</span> : null;
}

/** Stop asks first in every automation detail pane, with the same words. */
export function confirmStop(name: string) {
  return confirmDialog(
    "The current step is cancelled. Finished work stays available. A stopped automation can't be resumed.",
    {
      title: `Stop ${name}?`,
      confirmLabel: "Stop automation",
      cancelLabel: "Keep running",
      destructive: true,
    },
  );
}

/** Delete asks first wherever it is offered, and says what stays. */
export function confirmDelete(name: string, kind: AutomationKind) {
  return confirmDialog(
    `Its results, activity and records are deleted permanently.${
      kind === "research" ? " So are methods you kept from it." : ""
    } Files it already delivered and reviews it ran stay. Save anything else you want to keep first.`,
    {
      // A discovery is named by its topic, which can be a whole sentence.
      title:
        kind === "discovery"
          ? `Delete the discovery “${name}”?`
          : `Delete ${name}?`,
      confirmLabel: "Delete automation",
      cancelLabel: "Keep automation",
      destructive: true,
    },
  );
}

/** The last action in an ended automation's details. */
export function DeleteButton({
  disabled,
  onDelete,
}: {
  disabled: boolean;
  onDelete: () => void;
}) {
  return (
    <Button
      variant="quiet"
      className="text-danger"
      disabled={disabled}
      onClick={onDelete}
    >
      Delete…
    </Button>
  );
}

/** Read-only outline: each row is the step name plus a plain-language
 * sentence — never an internal kind id. */
export function Outline({
  steps,
  chain,
  level = 0,
}: {
  steps: Step[];
  chain?: Chain;
  level?: number;
}) {
  const scope: Chain = chain ?? {
    schemaVersion: 1,
    name: "",
    description: "",
    steps,
    limits: { maxActions: 64, deadlineHours: 168, actionTimeoutSecs: 7200 },
  };
  return (
    <ol
      className="task-outline"
      aria-label={level ? "Nested steps" : "Automation steps"}
    >
      {steps.map((step, i) => (
        <li key={step.id}>
          <div className="task-outline-row">
            <span className="task-step-number">{i + 1}</span>
            <span>{step.label}</span>
            <small>{describeStep(scope, step)}</small>
          </div>
          {step.kind === "repeat" ||
          step.kind === "while" ||
          step.kind === "forEach" ? (
            <Outline steps={step.steps} chain={scope} level={level + 1} />
          ) : step.kind === "if" ? (
            <>
              <Outline steps={step.thenSteps} chain={scope} level={level + 1} />
              {!!step.elseSteps?.length && (
                <Outline
                  steps={step.elseSteps}
                  chain={scope}
                  level={level + 1}
                />
              )}
            </>
          ) : step.kind === "parallel" ? (
            step.branches.map((branch, n) => (
              <Outline key={n} steps={branch} chain={scope} level={level + 1} />
            ))
          ) : step.kind === "chain" ? (
            <Outline steps={step.chain.steps} chain={scope} level={level + 1} />
          ) : null}
        </li>
      ))}
    </ol>
  );
}
