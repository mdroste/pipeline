/** Investigation setup's limits, and its tools and review. The fields stay
 * owned by the builder, so opening and closing a fold never resets a draft. */
import { useState } from "react";
import { displayPath } from "../../lib/displayPath";
import {
  newMission,
  type MissionBudget,
  type MissionChoices,
  type MissionDefinition,
  type MissionMethod,
} from "../../lib/missionClient";
import Checkbox from "../../ui/Checkbox";
import Fold from "../../ui/Fold";
import Notice from "../../ui/Notice";
import { AllowanceField, ReviewEstimate } from "../tasks/Budget";
import CountField from "../tasks/CountField";
import SelectField from "../tasks/SelectField";
import {
  ACTION_MINUTES,
  DEADLINE_HOURS,
  MAXIMUM_ACTIONS,
  RUNNING_HOURS,
} from "../tasks/limits";

type FieldsProps = {
  definition: MissionDefinition;
  onChange: (update: Partial<MissionDefinition>) => void;
};

const FOLDED_LIMITS = [
  "maxActions",
  "activeSeconds",
  "actionTimeoutSeconds",
  "deadlineHours",
  "maxStagnantRounds",
] as const satisfies (keyof MissionBudget)[];

/** The ranges are those of validate() in orchestration/missions/validate.rs. */
export function BudgetFields({ definition: d, onChange }: FieldsProps) {
  const { budget } = d;
  const limit = (update: Partial<MissionBudget>) =>
    onChange({ budget: { ...budget, ...update } });
  // Where it starts, so putting a limit back doesn't close it on the way.
  const [changed] = useState(() => {
    const usual = newMission(d.mode).budget;
    return FOLDED_LIMITS.some((key) => budget[key] !== usual[key]);
  });
  // One round plans, investigates and challenges, with a review between.
  const roundActions = d.policy.reviewProfileId ? 4 : 3;
  return (
    <>
      <div className="automation-step-row">
        <CountField
          label="Investigation rounds"
          min={1}
          max={32}
          value={budget.maxRounds}
          onChange={(maxRounds) => limit({ maxRounds })}
        />
        <AllowanceField
          cents={budget.maxApiCostCents}
          onChange={(maxApiCostCents) => limit({ maxApiCostCents })}
        />
      </div>
      <ReviewEstimate profile={d.policy.reviewProfileId} />
      {budget.maxActions < roundActions && (
        <Notice tone="warning" variant="inline" role="status">
          Raise {MAXIMUM_ACTIONS} to at least {roundActions} for one round.
        </Notice>
      )}
      <Fold title="More limits" open={changed}>
        <div className="automation-step-row mission-more-limits">
          <CountField
            label={MAXIMUM_ACTIONS}
            min={3}
            max={256}
            value={budget.maxActions}
            onChange={(maxActions) => limit({ maxActions })}
          />
          <CountField
            label={RUNNING_HOURS}
            min={0.1}
            max={168}
            step={0.1}
            value={budget.activeSeconds / 3600}
            onChange={(hours) =>
              limit({ activeSeconds: Math.round(hours * 3600) })
            }
          />
          <CountField
            label={ACTION_MINUTES}
            min={0.5}
            max={120}
            step={0.5}
            value={budget.actionTimeoutSeconds / 60}
            onChange={(minutes) =>
              limit({ actionTimeoutSeconds: Math.round(minutes * 60) })
            }
          />
          <CountField
            label={DEADLINE_HOURS}
            min={1}
            max={720}
            value={budget.deadlineHours}
            onChange={(deadlineHours) => limit({ deadlineHours })}
          />
          <CountField
            label="Stop after this many rounds without progress"
            min={1}
            max={8}
            value={budget.maxStagnantRounds}
            onChange={(maxStagnantRounds) => limit({ maxStagnantRounds })}
          />
        </div>
      </Fold>
    </>
  );
}

const toggle = (values: string[], id: string) =>
  values.includes(id) ? values.filter((v) => v !== id) : [...values, id];

export function ToolFields({
  definition: d,
  onChange,
  chosen,
  choices,
  methods,
  profiles,
}: FieldsProps & {
  /** Whether a conversation is chosen. Its tools can still be loading. */
  chosen: boolean;
  choices: MissionChoices | null;
  methods: MissionMethod[];
  profiles: { id: string; name: string }[];
}) {
  const policy = (update: Partial<MissionDefinition["policy"]>) =>
    onChange({ policy: { ...d.policy, ...update } });
  const { checkProfileIds, experimentIds } = d.policy;
  const computes = checkProfileIds.length > 0 || experimentIds.length > 0;
  const computeOff = !choices?.canHostCompute || d.policy.allowEdits;
  return (
    <div className="mission-tools">
      {!chosen && <p className="ui-muted">Choose a conversation first.</p>}
      {choices && (
        <p className="ui-muted break-words">
          Project folder: {displayPath(choices.root)}
        </p>
      )}
      <Checkbox
        disabled={!choices?.canEdit || computes}
        checked={d.policy.allowEdits}
        onChange={(allowEdits) => policy({ allowEdits })}
        label="Allow edits in a review copy"
      />
      {choices && !choices.canEdit && (
        <p className="ui-muted">
          To allow edits, choose a conversation that can change files and has
          File changes set to Review copy.
        </p>
      )}
      <Checkbox
        disabled={!choices?.commandNetwork}
        checked={d.policy.commandNetwork}
        onChange={(commandNetwork) => policy({ commandNetwork })}
        label="Allow internet access for commands (as in the conversation)"
      />
      <SelectField
        label="Additional review"
        value={d.policy.reviewProfileId ?? ""}
        onChange={(id) => policy({ reviewProfileId: id || null })}
        options={[
          { value: "", label: "Built-in critical review only" },
          ...profiles.map((p) => ({ value: p.id, label: p.name })),
        ]}
      />
      {choices && computeOff && (
        <p className="ui-muted">
          Commands and saved analysis plans run on the project folder, so an
          investigation that edits a review copy can’t use them.
        </p>
      )}
      {computes && !computeOff && (
        <p className="ui-muted">
          The commands and plans you select run with your computer’s
          permissions, including internet access.
        </p>
      )}
      <div>
        {choices && (
          <Fold title="Commands" detail={`${checkProfileIds.length} selected`}>
            {choices.checks.length ? (
              choices.checks.map((c) => (
                <Checkbox
                  key={c.id}
                  disabled={computeOff}
                  checked={checkProfileIds.includes(c.id)}
                  onChange={() =>
                    policy({ checkProfileIds: toggle(checkProfileIds, c.id) })
                  }
                  label={c.name}
                />
              ))
            ) : (
              <p className="ui-muted">
                Add and approve commands in Project settings → Commands.
              </p>
            )}
          </Fold>
        )}
        {!!choices?.experiments.length && (
          <Fold
            title="Saved analysis plans"
            detail={`${experimentIds.length} selected`}
          >
            {choices.experiments.map((c) => (
              <Checkbox
                key={c.id}
                disabled={computeOff}
                checked={experimentIds.includes(c.id)}
                onChange={() =>
                  policy({ experimentIds: toggle(experimentIds, c.id) })
                }
                label={c.title}
                description={c.kind === "experiment_plan" ? "Grid" : "Plan"}
              />
            ))}
          </Fold>
        )}
        {!!methods.length && (
          <Fold
            title="Saved research methods"
            detail={`${d.methodIds.length} selected`}
          >
            <p className="ui-muted">
              Choose methods to reuse. Their evidence and limitations are
              included.
            </p>
            {methods.map((method) => (
              <Checkbox
                key={method.id}
                checked={d.methodIds.includes(method.id)}
                onChange={() =>
                  onChange({ methodIds: toggle(d.methodIds, method.id) })
                }
                label={method.name}
                description={method.whenToUse}
              />
            ))}
          </Fold>
        )}
      </div>
    </div>
  );
}
