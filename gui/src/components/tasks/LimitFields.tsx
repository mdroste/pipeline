import type { Chain } from "../../lib/taskTypes";
import { AllowanceField } from "./Budget";
import CountField from "./CountField";
import { DEADLINE_HOURS, MAXIMUM_ACTIONS } from "./limits";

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
      <CountField
        label={MAXIMUM_ACTIONS}
        min={1}
        max={1024}
        value={limits.maxActions}
        onChange={(maxActions) => onChange({ ...limits, maxActions })}
      />
      <AllowanceField
        cents={limits.maxApiCostCents}
        onChange={(maxApiCostCents) => onChange({ ...limits, maxApiCostCents })}
      />
      <CountField
        label={DEADLINE_HOURS}
        min={1}
        max={8760}
        value={limits.deadlineHours}
        onChange={(deadlineHours) => onChange({ ...limits, deadlineHours })}
      />
    </div>
  );
}
