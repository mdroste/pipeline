/** Shared content rows: quiet text rows with no icon tiles. A row may end
 * with a status label and how long ago it changed, as on Automations. Each
 * owner chooses its own destination and primary action. */
import { useEffect, useState, type ReactNode } from "react";
import { Icon, type IconName } from "../../ui/icons";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import Field from "../../ui/Field";
import Fold from "../../ui/Fold";
import IconButton from "../../ui/IconButton";
import NumberField from "../../ui/NumberField";
import Skeleton from "../../ui/Skeleton";
import { router } from "../../lib/router";
import { dateTimeLabel, relativeTime, type TimeInput } from "../../lib/time";
import type { WorkspaceDestination } from "../../lib/workspaceNavigation";
import type { Tile } from "./layout";
import type { Project } from "./data";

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
/** The button below a list that opens the section's form for a new entry. */
export function AddButton({
  label,
  onClick,
}: {
  label: string;
  onClick: () => void;
}) {
  return (
    <Button size="sm" variant="quiet" onClick={onClick}>
      <Icon name="plus" />
      {label}
    </Button>
  );
}
/** The length of planned time, sent with its form under `name`. */
export function Minutes({
  name,
  initial,
  min,
}: {
  name: string;
  initial: number;
  min: number;
}) {
  const [minutes, set] = useState(initial);
  return (
    <Field label="Minutes">
      {(field) => (
        <NumberField
          id={field.id}
          name={name}
          value={minutes}
          onChange={set}
          min={min}
          max={1440}
          required
          className="ui-field-control"
        />
      )}
    </Field>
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
  expanded,
}: {
  title: string;
  meta?: string;
  /** Without one the row has nowhere to go and is plain text. */
  onClick?: () => void;
  lead?: ReactNode;
  extra?: ReactNode;
  /** A shared status label, such as <WorkStatus>, at the row's end. */
  status?: ReactNode;
  /** When it last changed, shown as "12 min ago" with the date on hover. */
  time?: TimeInput;
  /** For a row that opens in place instead of going somewhere. */
  expanded?: boolean;
}) {
  const ago = relativeTime(time);
  const content = (
    <>
      <span className="dash-copy">
        <strong>{title}</strong>
        {meta && <span>{meta}</span>}
      </span>
      {(status || ago) && (
        <span className="dash-end">
          {status}
          {ago && (
            <span className="dash-meta" title={dateTimeLabel(time)}>
              {ago}
            </span>
          )}
        </span>
      )}
    </>
  );
  return (
    <div className="dash-row">
      {lead}
      {onClick ? (
        <button
          type="button"
          className="dash-target"
          aria-expanded={expanded}
          onClick={onClick}
        >
          {content}
        </button>
      ) : (
        <div className="dash-target">{content}</div>
      )}
      {extra}
    </div>
  );
}
export function List({
  rows,
  limit,
  empty,
  emptyAction,
  pending,
  errors = [],
  projects = [],
  more,
  onShown,
}: {
  rows: ReactNode[];
  limit: number;
  empty: string;
  /** What to do about an empty list, when it still has to be set up. */
  emptyAction?: ReactNode;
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
        <Fold
          variant="quiet"
          className="dash-error"
          title={
            <span className="text-danger">
              Couldn’t refresh some data ({errors.length})
            </span>
          }
        >
          {errors.map(({ id, message }, i) => (
            <p key={id + i}>
              {projects.find((p) => p.id === id)?.name} {message}
            </p>
          ))}
        </Fold>
      )}
      {rows.length ? (
        rows.slice(0, expanded ? undefined : limit)
      ) : pending ? (
        <Skeleton label="Loading this section…" lines={3} />
      ) : (
        <EmptyState
          compact
          title={errors.length ? "Choose Refresh to retry." : empty}
          action={errors.length ? undefined : emptyAction}
        />
      )}
      {rows.length > limit && (
        <Button
          size="sm"
          variant="quiet"
          aria-expanded={expanded}
          onClick={() => set(!expanded)}
        >
          {expanded ? "Show fewer" : "Show more"}
          <Icon name={expanded ? "arrow-up" : "chevron-down"} />
        </Button>
      )}
      {(expanded || rows.length <= limit) && more}
    </>
  );
}
