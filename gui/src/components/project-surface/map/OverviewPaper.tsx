import { statusFacts, statusWarnings } from "../../../lib/project-map/derive";
import type { ProjectMap } from "../../../lib/project-map/types";
import type { OverviewAction } from "../../../lib/project-overview/types";
import { dateTimeLabel } from "../../../lib/time";
import Tooltip from "../../../ui/Tooltip";

const openFile = (path: string, line?: number): OverviewAction => ({
  kind: "file",
  label: "Open",
  location: { path, line },
});

/**
 * The line under the project's name: the paper's file, its last build, its
 * length, and the counts no section below states.
 */
export function OverviewStatus({
  map,
  onAction,
}: {
  map: ProjectMap;
  onAction: (action: OverviewAction) => void;
}) {
  if (!map.paper) return null;
  const facts = statusFacts(map, Date.now());
  return (
    <div className="map-status" aria-label="Paper status">
      <p>
        <Tooltip label={`Open ${map.paper.root}`}>
          <button
            type="button"
            className="map-path"
            onClick={() => onAction(openFile(map.paper!.root))}
          >
            {map.paper.root.split("/").at(-1)}
          </button>
        </Tooltip>
        {facts.map((fact, index) => (
          <span
            key={fact}
            title={index === 0 ? dateTimeLabel(map.built?.builtMs) : undefined}
          >
            {` · ${fact}`}
          </span>
        ))}
        {statusWarnings(map).map((label) => (
          <span key={label}>
            {" · "}
            <button
              type="button"
              className="map-warning"
              onClick={() => onAction({ kind: "tab", label, tab: "checks" })}
            >
              {label}
            </button>
          </span>
        ))}
      </p>
    </div>
  );
}
