import { useState } from "react";
import type { PipelineConfig } from "../lib/workflowTypes";
import {
  adaptiveAgentCount,
  adaptiveAgentRange,
  isAutoReview,
} from "../lib/autoReview";
import { makesOverview } from "../lib/callsModel";
import type { WaveSelection } from "../lib/workflowOverview";
import WaveDiagram from "./WaveDiagram";
import { selectedStep } from "./review-setup/reviewSteps";
import StepDetails from "./review-setup/StepDetails";

/** The diagram in the "Review steps" dialog. Selecting a stage shows its
 *  details below; only "Edit in designer" leaves setup. */
export default function RunPlanPreview({
  config,
  onEdit,
}: {
  config: PipelineConfig;
  /** Opens a stage in the designer; omitted while setup is busy. */
  onEdit?: (stageId: string) => void;
}) {
  const [selected, setSelected] = useState<WaveSelection | null>(null);
  const step = selected && selectedStep(selected, config);
  return (
    <div className="w-full max-w-2xl">
      <WaveDiagram
        steps={config.steps}
        merge={config.merge}
        inputMode={config.extraction?.input_mode}
        adaptiveReview={isAutoReview(config)}
        adaptiveAgentCount={adaptiveAgentCount(config)}
        adaptiveAgentRange={adaptiveAgentRange(config)}
        overview={makesOverview(config)}
        hideBookkeeping
        selectedId={selected}
        onSelect={(id) =>
          setSelected((current) => (current === id ? null : id))
        }
      />
      {step && (
        <section
          aria-label={`${step.label} details`}
          className="mt-4 border-t border-line pt-3"
        >
          <StepDetails step={step} onEdit={onEdit} />
        </section>
      )}
    </div>
  );
}
