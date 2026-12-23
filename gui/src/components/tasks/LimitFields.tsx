import type { Chain } from "../../lib/taskTypes";
import { AllowanceField } from "./Budget";
import { NumberField } from "./NumberField";

/** An automation's limits, with the ranges of validate() in
 * orchestration/definition.rs. */
export default function LimitFields({
  limits,
  onChange,
}: {
  limits: Chain["limits"];
  onChange: (limits: Chain["limits"]) => void;
}) {
  return (
    <div className="automation-step-row">
      <label className="task-field">
        Maximum assistant steps
        <NumberField
          min={1}
          max={1024}
          value={limits.maxActions}
          onChange={(maxActions) => onChange({ ...limits, maxActions })}
        />
      </label>
      <AllowanceField
        cents={limits.maxApiCostCents}
        onChange={(maxApiCostCents) => onChange({ ...limits, maxApiCostCents })}
      />
      <label className="task-field">
        Deadline (hours)
        <NumberField
          min={1}
          max={8760}
          value={limits.deadlineHours}
          onChange={(deadlineHours) => onChange({ ...limits, deadlineHours })}
        />
      </label>
    </div>
  );
}
