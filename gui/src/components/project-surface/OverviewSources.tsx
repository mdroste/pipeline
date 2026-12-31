import type {
  ProjectSignals,
  SignalSource,
} from "../../lib/project-overview/types";
import { dateTimeLabel } from "../../lib/time";
import Button from "../../ui/Button";
import Fold from "../../ui/Fold";
const labels: Record<SignalSource, string> = {
  builds: "Builds",
  reviews: "Reviews",
  responses: "Responses",
  automations: "Automations",
  repository: "Version control",
};
export default function OverviewSources({
  signals,
  onRefresh,
}: {
  signals: ProjectSignals;
  onRefresh: (source: SignalSource) => void;
}) {
  return (
    <Fold title="Sources and freshness" className="mt-3 text-ui-meta">
      {(Object.keys(labels) as SignalSource[]).map((key) => {
        const source = signals.sources?.[key];
        return (
          <div key={key}>
            <div className="overview-actions">
              <strong>{labels[key]}</strong>
              <span>
                {!source
                  ? "Not checked"
                  : source.state === "loading"
                    ? "Checking…"
                    : source.state === "not-applicable"
                      ? "Not applicable"
                      : source.state === "error"
                        ? "Unavailable"
                        : source.complete
                          ? "Loaded"
                          : "Partial"}
              </span>
              <Button
                size="sm"
                variant="link"
                className="-my-1"
                aria-label={`Refresh ${labels[key]}`}
                disabled={
                  source?.state === "loading" ||
                  source?.state === "not-applicable"
                }
                onClick={() => onRefresh(key)}
              >
                Refresh
              </Button>
            </div>
            {source && (
              <p>
                {source.scope}
                {source.fetchedAt
                  ? ` · Last loaded ${dateTimeLabel(source.fetchedAt)}`
                  : ""}
                {source.state === "error" && source.fetchedAt
                  ? " · Showing last known results"
                  : ""}
              </p>
            )}
            {source?.error && <p role="status">{source.error}</p>}
          </div>
        );
      })}
    </Fold>
  );
}
