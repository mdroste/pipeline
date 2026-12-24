import { useEffect, useState } from "react";
import type { PipelineConfig } from "../../lib/workflowTypes";
import { reviewStepLabel } from "../../lib/autoReview";
import { stepSelection } from "../../lib/workflowOverview";
import { useSetupReads } from "../reviewSetupReads";
import RunPlanPreview from "../RunPlanPreview";
import Button from "../../ui/Button";
import Dialog from "../../ui/Dialog";
import Notice from "../../ui/Notice";
import Skeleton from "../../ui/Skeleton";
import { Icon } from "../../ui/icons";
import StepDetails from "./StepDetails";
import { workbenchErrorMessage } from "../../lib/workbenchError";

/** The chosen workflow's steps as a numbered list, for Review details before a
 *  plan is prepared. Selecting a step shows its details in place, and the
 *  diagram opens in "Review steps"; only "Edit in designer" leaves setup. */
export default function ReviewWorkflowSteps({
  refreshKey,
  inputMode,
  hasInput,
  disabled,
  onConfigure,
}: {
  refreshKey: number;
  inputMode: string;
  hasInput: boolean;
  disabled: boolean;
  onConfigure: (stageId?: string) => void;
}) {
  const reads = useSetupReads(refreshKey);
  const [config, setConfig] = useState<PipelineConfig | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [diagram, setDiagram] = useState(false);
  const [open, setOpen] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setConfig(null);
    setError(null);
    reads
      .config()
      .then((value) => {
        if (live) setConfig(value);
      })
      .catch((cause) => {
        if (live) setError(workbenchErrorMessage(cause));
      });
    return () => {
      live = false;
    };
  }, [reads, attempt]);
  if (error)
    return (
      <Notice
        tone="error"
        role="alert"
        action={
          <Button size="sm" onClick={() => setAttempt((n) => n + 1)}>
            Retry
          </Button>
        }
      >
        Couldn't load the review steps. {error}
      </Notice>
    );
  if (!config) return <Skeleton label="Loading review steps…" lines={3} />;
  const steps = config.steps.filter((step) => step.enabled);
  const openInDesigner = (stageId?: string) => {
    setDiagram(false);
    onConfigure(stageId);
  };
  return (
    <section aria-label="Review steps">
      <div className="review-section-heading">
        <h3>Steps</h3>
        <Button size="sm" variant="quiet" onClick={() => setDiagram(true)}>
          View diagram
        </Button>
      </div>
      <ol className="review-step-list">
        {steps.map((step) => {
          const expanded = open === step.id;
          const detailsId = `review-step-details-${step.id}`;
          return (
            <li key={step.id}>
              <button
                type="button"
                className="review-step-toggle"
                aria-expanded={expanded}
                aria-controls={expanded ? detailsId : undefined}
                onClick={() => setOpen(expanded ? null : step.id)}
              >
                <span className="min-w-0 flex-1">
                  {reviewStepLabel(step.id, step.label)}
                  {step.run_if ? (
                    <span className="text-ink-muted"> (only when needed)</span>
                  ) : null}
                </span>
                <Icon
                  name="chevron-right"
                  className={`h-3.5 w-3.5 shrink-0 text-ink-muted transition-transform ${expanded ? "rotate-90" : ""}`}
                />
              </button>
              {expanded && (
                <div id={detailsId}>
                  <StepDetails
                    selection={stepSelection(step.id)}
                    config={config}
                    onEdit={disabled ? undefined : openInDesigner}
                  />
                </div>
              )}
            </li>
          );
        })}
      </ol>
      <Dialog
        open={diagram}
        onClose={() => setDiagram(false)}
        title="Review steps"
        size="lg"
      >
        <RunPlanPreview
          refreshKey={refreshKey}
          inputMode={inputMode}
          hasInput={hasInput}
          onOpenDesigner={disabled ? undefined : openInDesigner}
        />
      </Dialog>
    </section>
  );
}
