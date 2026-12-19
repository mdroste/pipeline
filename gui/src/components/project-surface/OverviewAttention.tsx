import { useRef, useState } from "react";
import type {
  OverviewAction,
  OverviewRow,
} from "../../lib/project-overview/types";
import {
  attentionVersion,
  deferred,
  orderAttention,
  priorityPinned,
  type AttentionPreferences,
} from "../../lib/project-overview/attention";
import {
  OverviewRowMenuItems,
  OverviewRowView,
  type RowPriority,
} from "./OverviewRows";
import WorkspaceMenu from "../WorkspaceMenu";
import { Icon } from "../../ui/icons";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import Checkbox from "../../ui/Checkbox";
import Tooltip from "../../ui/Tooltip";

export default function OverviewAttention({
  rows,
  preferences,
  onPreferences,
  onAction,
  preview = false,
  selected,
  onSelect,
}: {
  rows: OverviewRow[];
  preferences: AttentionPreferences;
  onPreferences: (value: AttentionPreferences) => void;
  onAction: (action: OverviewAction) => void;
  preview?: boolean;
  selected?: string;
  onSelect?: (id: string) => void;
}) {
  const [query, setQuery] = useState("");
  const [later, setLater] = useState(false);
  const [focused, setFocused] = useState(false);
  const order = useRef<string[]>([]);
  const menu = useContextMenu<OverviewRow>();
  const priority = (row: OverviewRow): RowPriority => ({
    pinned: priorityPinned(row, preferences),
    deferred: deferred(row, preferences),
    blocker: row.category === "blocker",
    togglePin: () =>
      onPreferences({
        ...preferences,
        [row.id]: {
          version: attentionVersion(row),
          pinned: !priorityPinned(row, preferences),
          pinnedUntil: new Date().setHours(24, 0, 0, 0),
        },
      }),
    toggleLater: () =>
      onPreferences({
        ...preferences,
        [row.id]: {
          version: attentionVersion(row),
          laterUntil: deferred(row, preferences) ? 0 : Date.now() + 86_400_000,
        },
      }),
  });
  const ranked = orderAttention(rows, preferences);
  if (!focused) order.current = ranked.map((row) => row.id);
  const stable = focused
    ? [...ranked].sort((a, b) => {
        const position = (id: string) => {
          const i = order.current.indexOf(id);
          return i < 0 ? Infinity : i;
        };
        return position(a.id) - position(b.id);
      })
    : ranked;
  const visible = stable.filter(
    (row) =>
      (later || !deferred(row, preferences)) &&
      `${row.text} ${row.detail ?? ""}`
        .toLocaleLowerCase()
        .includes(query.toLocaleLowerCase()),
  );
  return (
    <div
      className="overview-attention-list"
      onFocusCapture={() => setFocused(true)}
      onBlurCapture={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null))
          setFocused(false);
      }}
    >
      {!preview && (
        <div className="overview-actions">
          <input
            className="ui-input"
            type="search"
            aria-label="Find attention items"
            placeholder="Find an item…"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
          <Checkbox
            label="Include later"
            checked={later}
            onChange={(checked) => setLater(checked)}
          />
        </div>
      )}
      {(preview ? visible.slice(0, 3) : visible).map((row) => (
        <div
          className="overview-attention-item"
          key={row.id}
          data-selected={selected === row.id || undefined}
          data-category={row.category}
          data-stale={row.id.startsWith("output:") || undefined}
          onContextMenu={menu.onContextMenu(row)}
          onKeyDown={(event) => menu.onMenuKey(row, event)}
        >
          {preview ? (
            <>
              <button
                type="button"
                className="ov-row"
                title={[row.text, row.detail].filter(Boolean).join(" · ")}
                aria-pressed={onSelect ? selected === row.id : undefined}
                onClick={() =>
                  onSelect ? onSelect(row.id) : onAction(row.action)
                }
              >
                <Icon
                  name={
                    row.category === "blocker"
                      ? "warning"
                      : row.id.startsWith("output:")
                        ? "table"
                        : row.category === "task"
                          ? "tasks"
                          : row.action.kind === "notes"
                            ? "notes"
                            : "review"
                  }
                />
                <span>{row.text}</span>
              </button>
              {!onSelect && (
                <Tooltip label={row.action.label}>
                  <button
                    type="button"
                    className="ov-action"
                    aria-label={row.action.label}
                    onClick={() => onAction(row.action)}
                  >
                    {row.action.label.length > 16 ? "Open" : row.action.label}
                  </button>
                </Tooltip>
              )}
            </>
          ) : (
            <OverviewRowView row={row} onAction={onAction} />
          )}
          {priorityPinned(row, preferences) && (
            <span className="overview-meta">Pinned</span>
          )}
          <WorkspaceMenu label={`Actions for ${row.text}`}>
            <OverviewRowMenuItems
              row={row}
              onAction={onAction}
              priority={priority(row)}
            />
          </WorkspaceMenu>
        </div>
      ))}
      <ContextMenu menu={menu} label={`Actions for ${menu.target?.text ?? ""}`}>
        {menu.target && (
          <OverviewRowMenuItems
            row={menu.target}
            onAction={onAction}
            priority={priority(menu.target)}
          />
        )}
      </ContextMenu>
      {!preview && !visible.length && (
        <p className="overview-meta">
          {later
            ? "No matches."
            : "No matches due now. Include later to see items set aside."}
        </p>
      )}
    </div>
  );
}
