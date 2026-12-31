/** The one model list. Settings and conversations show one connection's
 * models, and New review shows every connected provider's under a heading.
 * Descriptions follow focus instead of repeating in every row. */
import { useId, useRef, useState } from "react";
import { Icon } from "../ui/icons";
import { moveFocusInList } from "../ui/listKeys";
import { localModelLabel } from "../lib/localModels";
import type { WorkspaceModel } from "../lib/workbench/runtimeTypes";
import "./WorkspaceModelPicker.css";

const OPTION = '[role="option"]:not([aria-disabled="true"])';

export interface ModelRow {
  /** Empty leaves the model to the connection. */
  value: string;
  label: string;
  description?: string;
  tag?: string;
  disabled?: boolean;
}

export interface ModelGroup {
  id: string;
  /** The heading; leave it out when the list has one group. */
  label?: string;
  /** Beside the heading, such as why the group has no models. */
  note?: string;
  rows: ModelRow[];
}

const keyOf = (group: string, value: string) => `${group}:${value}`;

/** The list itself: search, rows, and the description of the row in hand. */
export function ModelRows({
  groups,
  selected,
  disabled = false,
  warning,
  onChange,
}: {
  groups: ModelGroup[];
  selected: { group: string; value: string } | null;
  disabled?: boolean;
  warning?: string | false;
  onChange: (value: string, group: string) => void;
}) {
  const [query, setQuery] = useState("");
  const [preview, setPreview] = useState<string | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const descriptionId = useId();
  const chosen = selected && keyOf(selected.group, selected.value);
  const sought = query.trim().toLowerCase();
  const visible = groups.map((group) => ({
    ...group,
    rows: group.rows
      .filter((row) =>
        `${row.label} ${row.value}`.toLowerCase().includes(sought),
      )
      .map((row) => ({ ...row, key: keyOf(group.id, row.value) })),
  }));
  const rows = visible.flatMap((group) => group.rows);
  const described =
    rows.find((row) => row.key === preview) ??
    groups
      .flatMap((group) =>
        group.rows.map((row) => ({ ...row, key: keyOf(group.id, row.value) })),
      )
      .find((row) => row.key === chosen);
  const focusable = (
    rows.find((row) => row.key === chosen && !row.disabled) ??
    rows.find((row) => !row.disabled)
  )?.key;
  const row = (item: (typeof rows)[number], group: string) => (
    <div
      key={item.key}
      role="option"
      aria-label={`${item.label}${item.tag ? ` · ${item.tag}` : ""}`}
      tabIndex={!disabled && item.key === focusable ? 0 : -1}
      aria-selected={item.key === chosen}
      aria-disabled={disabled || item.disabled || undefined}
      aria-describedby={described?.key === item.key ? descriptionId : undefined}
      data-label={item.label}
      data-autofocus={item.key === focusable ? "" : undefined}
      title={item.label}
      onFocus={() => setPreview(item.key)}
      onMouseEnter={() => setPreview(item.key)}
      onClick={() => {
        if (!disabled && !item.disabled) onChange(item.value, group);
      }}
      className="workspace-model-option"
    >
      <span className="min-w-0 flex-1 truncate font-medium">{item.label}</span>
      {item.tag && <span className="workspace-model-tag"> {item.tag}</span>}
      <span className="w-4 shrink-0">
        {item.key === chosen && <Icon size="md" name="check" />}
      </span>
    </div>
  );

  return (
    <>
      {groups.reduce((count, group) => count + group.rows.length, 0) > 7 && (
        <label className="workspace-model-search">
          <Icon size="md" name="search" className="shrink-0" />
          <input
            aria-label="Search models"
            placeholder="Search models…"
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setPreview(null);
            }}
            onKeyDown={(event) => {
              if (event.key === "ArrowDown") {
                event.preventDefault();
                list.current?.querySelector<HTMLElement>(OPTION)?.focus();
              }
            }}
          />
        </label>
      )}
      <div
        ref={list}
        role="listbox"
        aria-label="Model"
        className="workspace-model-list"
        onMouseLeave={() => setPreview(null)}
        onKeyDown={(event) => {
          if (event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            (document.activeElement as HTMLElement | null)?.click();
          } else moveFocusInList(event, OPTION);
        }}
      >
        {visible.map((group) =>
          group.label === undefined ? (
            group.rows.map((item) => row(item, group.id))
          ) : group.rows.length || (group.note && !sought) ? (
            <div key={group.id} role="group" aria-label={group.label}>
              <p className="workspace-model-group" aria-hidden="true">
                {group.label}
                {group.note && <span>{group.note}</span>}
              </p>
              {group.rows.map((item) => row(item, group.id))}
            </div>
          ) : null,
        )}
      </div>
      {rows.length === 0 && sought && (
        <p role="status" className="px-3 py-4 text-ui-meta text-ink-muted">
          No matches.
        </p>
      )}
      {warning && (
        <p className="px-3 pb-2 text-ui-meta text-warning">{warning}</p>
      )}
      <p id={descriptionId} className="workspace-model-description">
        {described?.description}
      </p>
    </>
  );
}

/** What leaving the model unset means on a connection. */
export const automaticModel = (provider: string) =>
  `Uses the default model from your ${provider} connection.`;

/** One connection's models, with Automatic first. A saved model the
 *  connection no longer lists stays visible and can't be chosen again. */
export default function WorkspaceModelList({
  models,
  automaticLabel = "Automatic",
  savedModelLabel,
  model,
  disabled,
  unknownModel,
  provider,
  onChange,
}: {
  models: WorkspaceModel[];
  automaticLabel?: string;
  savedModelLabel?: string;
  model: string;
  disabled: boolean;
  unknownModel: boolean;
  provider: string;
  onChange: (value: string) => void;
}) {
  const rows: ModelRow[] = [
    { value: "", label: automaticLabel, description: automaticModel(provider) },
    ...(unknownModel
      ? [
          {
            value: model,
            label: savedModelLabel || localModelLabel(model),
            description: savedModelLabel
              ? "This saved role is preserved. Choose an exact model to replace it."
              : "No longer offered. Choose another model.",
            tag: savedModelLabel ? "Saved role" : "Unavailable",
            disabled: true,
          },
        ]
      : []),
    ...models.map((item) => ({
      value: item.model,
      label: item.displayName,
      description: item.description,
      tag: item.isDefault ? "Default" : "",
    })),
  ];
  return (
    <ModelRows
      groups={[{ id: "models", rows }]}
      selected={{ group: "models", value: model }}
      disabled={disabled}
      warning={
        unknownModel &&
        !savedModelLabel &&
        `${localModelLabel(model)} is no longer offered. Choose another model.`
      }
      onChange={onChange}
    />
  );
}
