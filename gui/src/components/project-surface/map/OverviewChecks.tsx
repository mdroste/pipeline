import { Icon } from "../../../ui/icons";
import {
  attentionFirst,
  checkTone,
  folderRows,
} from "../../../lib/project-map/derive";
import type {
  MapCheck,
  ProjectChecks,
  ProjectMap,
} from "../../../lib/project-map/types";
import type { OverviewAction } from "../../../lib/project-overview/types";

/** The mark before a check: a tick when it holds, a dot when it needs a look. */
export function CheckMark({ status }: { status: MapCheck["status"] }) {
  return status === "pass" ? (
    <Icon name="check" className="map-check-mark ui-status--ok" />
  ) : (
    <span
      className={`map-check-mark ui-status--${checkTone(status)}`}
      data-hollow={status === "attention" ? undefined : true}
    >
      <i aria-hidden="true" className="ui-status-dot" />
    </span>
  );
}

export const CHECK_STATUS_LABEL: Record<MapCheck["status"], string> = {
  pass: "Holds",
  attention: "Needs a look",
  info: "For information",
  unknown: "Could not be checked",
};

/** The checks in short: what needs a look first, each a link to its evidence. */
export default function OverviewChecks({
  checks,
  loading,
  onAction,
}: {
  checks: ProjectChecks | null;
  loading: boolean;
  onAction: (action: OverviewAction) => void;
}) {
  if (!checks?.checks.length) return null;
  const rows = attentionFirst(checks.checks);
  const shown = rows.slice(0, 7);
  const open = (id?: string) =>
    onAction({ kind: "tab", label: "Checks", tab: "checks", targetId: id });
  return (
    <section className="overview-card map-checks" aria-label="Checks">
      <div className="overview-card-heading">
        <h2>
          Checks
          <span className="map-heading-meta">
            {loading ? "reading the folder…" : "of the files as they are now"}
          </span>
        </h2>
        <button
          type="button"
          className="project-home-link"
          onClick={() => open()}
        >
          All checks →
        </button>
      </div>
      <ul className="map-check-list">
        {shown.map((check) => (
          <li key={check.id}>
            <button type="button" onClick={() => open(check.id)}>
              <CheckMark status={check.status} />
              <span className="map-check-title">{check.title}</span>
              <span className="map-check-detail">{check.detail}</span>
              <span className="sr-only">
                {CHECK_STATUS_LABEL[check.status]}
              </span>
            </button>
          </li>
        ))}
      </ul>
      {rows.length > shown.length && (
        <p className="overview-meta">
          {rows.length - shown.length} more on the Checks tab.
        </p>
      )}
    </section>
  );
}

const ROLE_ICON = {
  paper: "manuscript",
  slides: "media",
  code: "code",
  outputs: "result",
  data: "data",
} as const;

/** How the folder's layout was read: where the paper, code and data are. */
export function OverviewFolder({
  map,
  onAction,
  onReload,
  flat = false,
}: {
  map: ProjectMap;
  onAction: (action: OverviewAction) => void;
  onReload?: () => void;
  /** A section of a project page instead of an Overview card. */
  flat?: boolean;
}) {
  const rows = folderRows(map);
  if (!rows.length) return null;
  return (
    <section
      className={`${flat ? "project-section" : "overview-card"} map-folder`}
      aria-label="How Pipeline reads this folder"
    >
      <div className="overview-card-heading">
        <h2>How Pipeline reads this folder</h2>
        {onReload && (
          <button
            type="button"
            className="project-home-link"
            onClick={onReload}
          >
            Read again
          </button>
        )}
      </div>
      <ul className="map-folder-rows">
        {rows.map((row) => (
          <li key={row.id}>
            <span className="map-folder-icon">
              <Icon name={ROLE_ICON[row.id]} />
            </span>
            <strong>{row.label}</strong>
            <span className="map-folder-where">
              <span className="map-mono">{row.where}</span>
              <small>{row.detail}</small>
            </span>
            {row.open && (
              <button
                type="button"
                className="project-home-link"
                onClick={() =>
                  onAction({
                    kind: "file",
                    label: "Open",
                    location: { path: row.open! },
                  })
                }
              >
                Open
              </button>
            )}
          </li>
        ))}
      </ul>
      {!map.paper && (
        <p className="overview-meta">
          No paper was found in this folder, in LaTeX, Quarto, R Markdown or
          Word, so there is no outline and no list of tables and figures yet.
        </p>
      )}
    </section>
  );
}
