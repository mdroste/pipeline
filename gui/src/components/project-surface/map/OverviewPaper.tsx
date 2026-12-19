import { statusFacts, statusPills } from "../../../lib/project-map/derive";
import type { ProjectMap } from "../../../lib/project-map/types";
import type { OverviewAction } from "../../../lib/project-overview/types";
import Tooltip from "../../../ui/Tooltip";

const openFile = (path: string, line?: number): OverviewAction => ({
  kind: "file",
  label: "Open",
  location: { path, line },
});

/**
 * The line under the project's name: the paper's file, its last build, its
 * length, and a short count of what needs a look.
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
        {facts.map((fact) => (
          <span key={fact}> · {fact}</span>
        ))}
      </p>
      {statusPills(map).map((pill) => (
        <button
          key={pill.id}
          type="button"
          className="map-pill"
          data-tone={pill.tone}
          onClick={() =>
            onAction({ kind: "tab", label: pill.label, tab: pill.tab })
          }
        >
          <i aria-hidden="true" className="ui-status-dot" />
          {pill.label}
        </button>
      ))}
    </div>
  );
}
