import Button from "../../ui/Button";
import Fold from "../../ui/Fold";
import Notice from "../../ui/Notice";
import SectionHeading from "../../ui/SectionHeading";
import { plural } from "../../lib/format";
import type { StepConfig } from "../../lib/workflowTypes";
import type { WorkflowLintWarning } from "../../lib/workflowLint";

const FIELD_LABELS: Record<WorkflowLintWarning["field"], string> = {
  prompt: "Prompt",
  condition: "Run condition",
  iteration: "Repeated items",
};

export default function WorkflowWarnings({
  warnings,
  steps,
  onSelect,
}: {
  warnings: WorkflowLintWarning[];
  steps: StepConfig[];
  onSelect: (warning: WorkflowLintWarning) => void;
}) {
  if (!warnings.length) return null;
  const groups = [...new Set(warnings.map((warning) => warning.stepId))];
  return (
    <Notice tone="warning" className="designer-notice">
      <Fold
        variant="row"
        open
        title="Step references"
        detail={plural(warnings.length, "warning")}
      >
        <div className="space-y-3">
          {groups.map((id) => (
            <div key={id}>
              <SectionHeading level={3} look="label">
                {steps.find((step) => step.id === id)?.label || id}
              </SectionHeading>
              <ul>
                {warnings
                  .filter((warning) => warning.stepId === id)
                  .map((warning, index) => (
                    <li key={index}>
                      <Button
                        variant="link"
                        size="sm"
                        align="start"
                        onClick={() => onSelect(warning)}
                      >
                        {FIELD_LABELS[warning.field]}: {warning.message}
                      </Button>
                    </li>
                  ))}
              </ul>
            </div>
          ))}
        </div>
      </Fold>
    </Notice>
  );
}
