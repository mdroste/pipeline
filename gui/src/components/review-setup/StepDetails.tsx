import Button from "../../ui/Button";
import { Fact, Facts } from "../../ui/Facts";
import type { ReviewStep } from "./reviewSteps";

/** What one step of a review reads, which model runs it and what it produces.
 *  Changing the step is the designer's job, so "Edit in designer" is the only
 *  way out of setup from here. */
export default function StepDetails({
  step,
  onEdit,
}: {
  step: ReviewStep;
  /** Opens the step in the designer; omitted while setup is busy. */
  onEdit?: (stageId: string) => void;
}) {
  return (
    <>
      {step.description && (
        <p className="pb-2 text-ui-label text-ink-muted">{step.description}</p>
      )}
      <Facts>
        {step.facts.map(([label, value]) => (
          <Fact key={label} label={label}>
            {value}
          </Fact>
        ))}
      </Facts>
      {onEdit && (
        <Button size="sm" variant="link" onClick={() => onEdit(step.selection)}>
          Edit in designer
        </Button>
      )}
    </>
  );
}
