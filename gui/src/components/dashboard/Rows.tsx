/** Shared content rows: quiet text rows with no icon tiles. A row may end
 * with a status label and a muted time, as on Automations. Each owner chooses
 * its own destination and primary action. */
import { useEffect, useState, type ReactNode } from "react";
import { Icon, type IconName } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import EmptyState from "../../ui/EmptyState";
import Skeleton from "../../ui/Skeleton";
import { router } from "../../lib/router";
import { dateTimeLabel } from "../../lib/time";
import type { WorkspaceDestination } from "../../lib/workspaceNavigation";
import type { Tile } from "./layout";
import type { Project } from "./data";

export const small = "ui-button ui-button--sm";
export const quiet = small + " ui-button--quiet";
export const primary = small + " ui-button--primary";
/** Opens a project view, on one of the project's folders when it is named. */
export const project = (
  projectId: string,
  destination: WorkspaceDestination,
  folderId?: string | null,
) =>
  void router.navigate({
    page: "workspace",
    surface: "project",
    projectId,
    destination,
    ...(folderId ? { folderId } : {}),
  });
/** An exact moment, such as a due date: "Dec 16, 2026, 3:04 PM". */
export const date = (value: string | number) => dateTimeLabel(value);
export type Props = {
  tile: Tile;
  projects: Project[];
  ids: string[];
  revision: number;
  autoRevision: number;
  refresh: () => void;
};
export function Action({
  label,
  icon,
  onClick,
  disabled,
}: {
  label: string;
  icon: IconName;
  onClick: () => void;
  disabled?: boolean;
}) {
  return (
    <IconButton label={label} size="sm" disabled={disabled} onClick={onClick}>
      <Icon name={icon} />
    </IconButton>
  );
}
export function Row({
  title,
  meta,
  onClick,
  lead,
  extra,
  status,
  time,
}: {
  title: string;
  meta: string;
  onClick: () => void;
  lead?: ReactNode;
  extra?: ReactNode;
  /** A shared status label, such as <WorkStatus>, at the row's end. */
  status?: ReactNode;
  /** A muted time beside the status, such as "12 min ago". */
  time?: string;
}) {
  return (
    <div className="dash-row">
      {lead}
      <button type="button" className="dash-target" onClick={onClick}>
        <span className="dash-copy">
          <strong>{title}</strong>
          <span>{meta}</span>
        </span>
        {status || time ? (
          <span className="dash-end">
            {status}
            {time && <span className="dash-meta">{time}</span>}
          </span>
        ) : (
          !extra && (
            <Icon
              name="chevron-right"
              className="h-4 w-4 shrink-0 text-ink-muted"
            />
          )
        )}
      </button>
      {extra}
    </div>
  );
}
export function List({
  rows,
  limit,
  empty,
  pending,
  errors = [],
  projects = [],
  more,
  onShown,
}: {
  rows: ReactNode[];
  limit: number;
  empty: string;
  pending: boolean;
  errors?: { id: string; message: string }[];
  projects?: Project[];
  more?: ReactNode;
  /** Hears how many rows are on screen. */
  onShown?: (count: number) => void;
}) {
  const [expanded, set] = useState(false);
  const shown = expanded ? rows.length : Math.min(rows.length, limit);
  useEffect(() => onShown?.(shown), [onShown, shown]);
  return (
    <>
      {errors.length > 0 && (
        <details className="dash-error">
          <summary>Couldn't refresh some data ({errors.length})</summary>
          {errors.map(({ id, message }, i) => (
            <p key={id + i}>
              {projects.find((p) => p.id === id)?.name} {message}
            </p>
          ))}
        </details>
      )}
      {rows.length ? (
        rows.slice(0, expanded ? undefined : limit)
      ) : pending ? (
        <Skeleton label="Loading this section…" lines={3} />
      ) : (
        <EmptyState
          compact
          title={errors.length ? "Choose Refresh to retry." : empty}
        />
      )}
      {rows.length > limit && (
        <button
          className={quiet}
          aria-expanded={expanded}
          onClick={() => set(!expanded)}
        >
          {expanded ? "Show fewer" : "Show more"}
          <Icon
            name={expanded ? "arrow-up" : "chevron-down"}
            className="h-4 w-4"
          />
        </button>
      )}
      {(expanded || rows.length <= limit) && more}
    </>
  );
}
