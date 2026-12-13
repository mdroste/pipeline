/** Shared content rows. Each owner chooses its own destination and primary action. */
import { useState, type ReactNode } from "react";
import { Icon, type IconName } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import { router } from "../../lib/router";
import type { WorkspaceDestination } from "../../lib/workspaceNavigation";
import type { Tile } from "./layout";
import type { Project } from "./data";

export const small = "ui-button ui-button--sm";
export const quiet = small + " ui-button--quiet";
export const primary = small + " ui-button--primary";
export const project = (projectId: string, destination: WorkspaceDestination) =>
  void router.navigate({
    page: "workspace",
    surface: "project",
    projectId,
    destination,
  });
export const date = (value: string | number) =>
  new Date(value).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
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
  icon,
  onClick,
  lead,
  extra,
  tone,
}: {
  title: string;
  meta: string;
  icon?: IconName;
  onClick: () => void;
  lead?: ReactNode;
  extra?: ReactNode;
  tone?: "warning" | "running" | "success";
}) {
  return (
    <div className="dash-row">
      {lead}
      <button type="button" className="dash-target" onClick={onClick}>
        {icon && (
          <span className={"dash-symbol " + (tone ?? "")}>
            <Icon name={icon} />
          </span>
        )}
        <span className="dash-copy">
          <strong>{title}</strong>
          <span>{meta}</span>
        </span>
        {!extra && (
          <Icon
            name="chevron-right"
            className="h-4 w-4 shrink-0 text-ink-muted"
          />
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
}: {
  rows: ReactNode[];
  limit: number;
  empty: string;
  pending: boolean;
  errors?: { id: string; message: string }[];
  projects?: Project[];
  more?: ReactNode;
}) {
  const [expanded, set] = useState(false);
  return (
    <>
      {errors.length > 0 && (
        <details className="dash-error">
          <summary>Some data could not be refreshed ({errors.length})</summary>
          {errors.map(({ id, message }, i) => (
            <p key={id + i}>
              {projects.find((p) => p.id === id)?.name} {message}
            </p>
          ))}
        </details>
      )}
      {rows.length ? (
        rows.slice(0, expanded ? undefined : limit)
      ) : (
        <p className="dash-empty" role="status">
          {pending
            ? "Loading…"
            : errors.length
              ? "Refresh to try again."
              : empty}
        </p>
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
