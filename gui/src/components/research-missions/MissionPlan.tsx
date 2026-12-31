/** An investigation's plan and permissions before it starts: where it works,
 * what its assistants may do, which commands and plans starting approves, and
 * when it stops. The setup check, a draft's pane and the Plan fold show it,
 * each in its own frame.
 * Execution records and capture fingerprints stay in Technical details. */
import { READ_ONLY_MEANING } from "../../lib/assistantAccess";
import { Fact, Facts } from "../../ui/Facts";
import Fold from "../../ui/Fold";
import { displayPath } from "../../lib/displayPath";
import { plural } from "../../lib/format";
import { newMission, type Mission } from "../../lib/missionClient";
import { limitFacts } from "../tasks/limits";

export default function MissionPlan({ mission: m }: { mission: Mission }) {
  const { budget } = m.definition;
  const checks = m.capabilities.filter((c) => c.kind === "check").length;
  const plans = m.capabilities.filter((c) => c.kind === "experiment").length;
  return (
    <>
      <Facts>
        <Fact label="Folder">{displayPath(m.scope.runtimeRoot)}</Fact>
        <Fact label="File access">
          {m.definition.policy.allowEdits
            ? "The investigator can edit a review copy of the project. The planner and reviewer have read-only access."
            : READ_ONLY_MEANING}
        </Fact>
        <Fact label="Internet access for commands">
          {m.definition.policy.commandNetwork
            ? "As the conversation allows"
            : "Off"}
        </Fact>
        <Fact label="Computation">
          {plural(checks, "command")} · {plural(plans, "saved analysis plan")}
        </Fact>
        <Fact label="Additional review">
          {Object.values(m.scope.profiles)
            .map((p) => p.profileName)
            .join(", ") || "Built-in critical review"}
        </Fact>
        {[
          ["Investigation rounds", String(budget.maxRounds)] as const,
          ...limitFacts({
            ...budget,
            actionTimeoutSeconds:
              budget.actionTimeoutSeconds ===
              newMission(m.definition.mode).budget.actionTimeoutSeconds
                ? undefined
                : budget.actionTimeoutSeconds,
          }),
        ].map(([label, value]) => (
          <Fact key={label} label={label}>
            {value}
          </Fact>
        ))}
        <Fact label="Stopping rule">
          Every original criterion assessed as met with evidence, a resource
          limit, or {plural(budget.maxStagnantRounds, "round")} without
          progress.
        </Fact>
      </Facts>
      {!!m.capabilities.length && (
        <Fold title="Commands and plans this automation may run">
          <ul>
            {m.capabilities.map((c) => (
              <li key={`${c.kind}-${c.id}`}>
                <strong>{c.name}</strong>{" "}
                <span className="ui-muted">
                  {c.kind === "experiment" ? "Saved analysis plan" : "Command"}{" "}
                  · up to {plural(c.timeoutSeconds, "second")}
                </span>
              </li>
            ))}
          </ul>
          <p className="ui-muted">
            Starting approves these. Each plan uses a new copy of its saved
            inputs and runs with your computer’s permissions. If a command
            changes, approve it again in Project settings → Commands, then
            retry.
          </p>
        </Fold>
      )}
    </>
  );
}
