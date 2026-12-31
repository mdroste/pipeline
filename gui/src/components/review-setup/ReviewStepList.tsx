import { useState } from "react";
import type { PipelineConfig } from "../../lib/workflowTypes";
import RunPlanPreview from "../RunPlanPreview";
import Button from "../../ui/Button";
import Dialog from "../../ui/Dialog";
import Fold from "../../ui/Fold";
import SectionHeading from "../../ui/SectionHeading";
import { reviewSteps, type PreparedSteps } from "./reviewSteps";
import StepDetails from "./StepDetails";

/** The one list of a review's steps, before and after it is prepared. A step
 *  opens in place to what it reads, and the diagram opens in "Review steps";
 *  only "Edit in designer" leaves setup. */
export default function ReviewStepList({
  config,
  prepared,
  diagram = true,
  onConfigure,
}: {
  config: PipelineConfig;
  prepared?: PreparedSteps;
  /** The tutorial has no diagram to open. */
  diagram?: boolean;
  /** Opens a step in the designer; omitted while setup is busy. */
  onConfigure?: (stageId?: string) => void;
}) {
  const [drawn, setDrawn] = useState(false);
  const steps = reviewSteps(config, prepared);
  const edit =
    onConfigure &&
    ((stageId: string) => {
      setDrawn(false);
      onConfigure(stageId);
    });
  return (
    <div>
      <SectionHeading
        level={3}
        action={
          diagram && (
            <Button size="sm" variant="quiet" onClick={() => setDrawn(true)}>
              View diagram
            </Button>
          )
        }
      >
        Steps
      </SectionHeading>
      {steps.length > 0 ? (
        // Safari drops the list role of a list drawn without markers.
        <ol
          role="list"
          aria-label="Review steps"
          className="divide-y divide-line"
        >
          {steps.map((step, index) => (
            <li key={step.selection}>
              <Fold
                variant="row"
                title={
                  <>
                    <span
                      aria-hidden="true"
                      className="mr-1.5 font-normal text-ink-muted tabular-nums"
                    >
                      {index + 1}
                    </span>
                    {step.label}
                  </>
                }
                detail={step.detail}
              >
                <StepDetails step={step} onEdit={edit} />
              </Fold>
            </li>
          ))}
        </ol>
      ) : (
        <p className="text-ui-label text-ink-muted">No steps</p>
      )}
      <Dialog
        open={drawn}
        onClose={() => setDrawn(false)}
        title="Review steps"
        size="lg"
      >
        <RunPlanPreview config={config} onEdit={edit} />
      </Dialog>
    </div>
  );
}
