/** An investigation's plan and permissions before it starts: where it works,
 * what its roles may do, which computations starting approves, and when it
 * stops. Setup's review screen and a draft's detail pane both show it.
 * Execution records and capture fingerprints stay in Technical details. */
import { displayPath } from "../../lib/displayPath";
import type { Mission } from "../../lib/missionClient";

export default function MissionPlan({
  mission: m,
  heading = true,
}: {
  mission: Mission;
  /** Off on the review screen, which has its own heading. */
  heading?: boolean;
}) {
  const checks = m.capabilities.filter((c) => c.kind === "check").length;
  const variants = m.capabilities.filter((c) => c.kind === "experiment").length;
  return (
    <div className="task-scope">
      {heading && <h3>Plan and permissions</h3>}
      <dl>
        <dt>Folder</dt>
        <dd>{displayPath(m.scope.runtimeRoot)}</dd>
        <dt>Starts</dt>
        <dd>When you choose Start automation</dd>
        <dt>Role conversations</dt>
        <dd>
          Separate assistants plan, investigate, and critically review the work.
          They can search the selected project and read its saved sources.
        </dd>
        <dt>File access</dt>
        <dd>
          {m.definition.policy.allowEdits
            ? "The investigator can edit the task’s working copy. The planner and reviewer have read-only access."
            : "Inspect only."}
        </dd>
        <dt>Internet access for commands</dt>
        <dd>
          {m.definition.policy.commandNetwork
            ? "Uses the source conversation’s existing network permission."
            : "Disabled."}
        </dd>
        <dt>Computation</dt>
        <dd>
          {checks} configured checks · {variants} saved analysis variants
        </dd>
        <dt>Additional review</dt>
        <dd>
          {Object.values(m.scope.profiles)
            .map((p) => p.profileName)
            .join(", ") || "Built-in critical review"}
        </dd>
        <dt>Limits</dt>
        <dd>
          {m.definition.budget.maxRounds} rounds ·{" "}
          {m.definition.budget.maxActions} actions ·{" "}
          {m.definition.budget.activeSeconds / 3600} active hours
        </dd>
        <dt>Stopping rule</dt>
        <dd>
          Every original criterion assessed as met with evidence, a resource
          limit, or {m.definition.budget.maxStagnantRounds} rounds without
          progress.
        </dd>
      </dl>
      {!!m.capabilities.length && (
        <details className="task-disclosure">
          <summary>Computations starting approves</summary>
          <ul>
            {m.capabilities.map((c) => (
              <li key={`${c.kind}-${c.id}`}>
                <strong>{c.name}</strong>{" "}
                <span className="task-muted">
                  {c.kind === "experiment" ? "Analysis variant" : "Check"} · up
                  to {c.timeoutSeconds} seconds
                </span>
              </li>
            ))}
          </ul>
          <p className="task-muted">
            Each analysis uses a new copy of its saved inputs and runs with your
            computer’s permissions. Starting approves the listed variants. If a
            check or plan changes, approve it again in the project's Results
            view, then retry.
          </p>
        </details>
      )}
    </div>
  );
}
