import type { RosterEntry } from "../lib/reviewModelTypes";
import { localModelLabel } from "../lib/localModels";
import { PROVIDER_LABELS, type Provider } from "../lib/providers";
import { rosterSourceLabel, rosterStepLabel } from "../lib/modelChoice";
import { preparationNote } from "../lib/stageLabels";
import { effortLabel } from "../lib/thinkingLevels";
import Fold from "../ui/Fold";
import { rosterModel } from "./review-setup/reviewSteps";

/** The model that runs every step, or null when steps differ. The backup runs
 *  only at a usage limit, so it doesn't count. An API connection is named,
 *  because its calls are billed. */
function onlyModel(entries: RosterEntry[]): string | null {
  const running = entries.filter((entry) => entry.stage !== "fallback");
  const keys = running.map((entry) =>
    JSON.stringify([entry.provider, entry.transport, entry.model]),
  );
  if (new Set(keys).size !== 1) return null;
  const [entry] = running;
  return entry.transport === "api" && entry.provider !== "local"
    ? `${rosterModel(entry)} · API connection`
    : rosterModel(entry);
}

/** Render the immutable launch plan, never the current global settings. One
 *  model for the whole review is named on the closed fold. */
export default function PreparedModelTable({
  entries,
}: {
  entries?: RosterEntry[];
}) {
  if (!entries)
    return (
      <p role="status" className="text-ui-meta text-ink-muted">
        Model details are unavailable for this plan. Close the details and start
        again to check them.
      </p>
    );
  if (entries.length === 0)
    return (
      <p className="text-ui-meta text-ink-muted">
        This plan has no model calls.
      </p>
    );
  const single = onlyModel(entries);
  return (
    <Fold title="Models by step" detail={single} open={!single}>
      <div className="overflow-x-auto">
        <table className="ui-table" aria-label="Models by step">
          <thead>
            <tr>
              {["Step", "Provider / model", "Thinking", "Set by"].map(
                (label) => (
                  <th key={label} scope="col">
                    {label}
                  </th>
                ),
              )}
            </tr>
          </thead>
          <tbody>
            {entries.map((entry, index) => (
              <tr key={index}>
                <th scope="row">
                  {rosterStepLabel(entry)}
                  {entry.note && (
                    <span className="mt-1 block text-ui-meta text-ink-muted">
                      {preparationNote(entry.note)}
                    </span>
                  )}
                </th>
                <td>
                  {PROVIDER_LABELS[entry.provider as Provider] ??
                    entry.provider}{" "}
                  ·{" "}
                  {entry.provider === "local"
                    ? "Local server"
                    : entry.transport === "api"
                      ? "API connection"
                      : "Account connection"}
                  <br />
                  {entry.model.mode === "pinned"
                    ? localModelLabel(entry.model.model)
                    : "Automatic"}
                </td>
                <td>
                  {entry.effort
                    ? effortLabel(entry.effort)
                    : "Provider default"}
                </td>
                <td>{rosterSourceLabel(entry)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </Fold>
  );
}
