import { Icon } from "../../ui/icons";
import Button from "../../ui/Button";
import IconButton from "../../ui/IconButton";
import { useState, type MouseEventHandler } from "react";
import type {
  OverviewAction,
  OverviewBlock,
  OverviewRow,
} from "../../lib/project-overview/types";
import { copyText } from "../../lib/clipboard";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { MenuGroups, MenuItem } from "../../ui/Menu";

/** An attention item's presentation priority; it changes no record. */
export interface RowPriority {
  pinned: boolean;
  deferred: boolean;
  /** A blocker leaves the list only once it is resolved. */
  blocker: boolean;
  togglePin: () => void;
  toggleLater: () => void;
}

/**
 * The one action list for an Overview row: its own action, then copying its
 * text, then an attention item's priority. The attention ⋯ menu and
 * right-click show the same items.
 */
export function OverviewRowMenuItems({
  row,
  busy,
  onAction,
  priority,
}: {
  row: OverviewRow;
  busy?: boolean;
  onAction: (action: OverviewAction) => void;
  priority?: RowPriority;
}) {
  return (
    <MenuGroups
      groups={[
        [
          <MenuItem
            disabled={busy && row.action.kind === "fetch"}
            onSelect={() => onAction(row.action)}
          >
            {row.action.label}
          </MenuItem>,
        ],
        [
          <MenuItem onSelect={() => void copyText(row.text, "text")}>
            Copy text
          </MenuItem>,
        ],
        !priority
          ? []
          : priority.blocker
            ? [<MenuItem disabled>Resolve this blocker to clear it.</MenuItem>]
            : [
                <MenuItem onSelect={priority.togglePin}>
                  {priority.pinned ? "Unpin priority" : "Pin for today"}
                </MenuItem>,
                <MenuItem onSelect={priority.toggleLater}>
                  {priority.deferred ? "Bring back now" : "Later · 24 hours"}
                </MenuItem>,
              ],
      ]}
    />
  );
}

export function OverviewRowView({
  row,
  busy,
  onAction,
  onContextMenu,
}: {
  row: OverviewRow;
  busy?: boolean;
  onAction: (action: OverviewAction) => void;
  onContextMenu?: MouseEventHandler<HTMLDivElement>;
}) {
  return (
    <div
      className="project-overview-row"
      data-attention={row.attention || undefined}
      onContextMenu={onContextMenu}
    >
      <div>
        <p title={row.text}>{row.text}</p>
        {row.detail && (
          <p className="project-home-meta" title={row.detail}>
            {row.detail}
          </p>
        )}
      </div>
      <Button
        size="sm"
        variant="link"
        className="-my-1 max-w-48 justify-self-end text-right"
        data-project-tour={
          row.action.kind === "run" ? "open-report" : undefined
        }
        disabled={busy && row.action.kind === "fetch"}
        onClick={() => onAction(row.action)}
      >
        {busy && row.action.kind === "fetch" ? "Checking…" : row.action.label}
      </Button>
    </div>
  );
}

/** Every derived row stays reachable without making the dashboard grow. */
export default function OverviewRows({
  block,
  busy,
  onAction,
  pageSize = 3,
  preview = false,
}: {
  block: OverviewBlock;
  busy?: boolean;
  onAction: (action: OverviewAction) => void;
  pageSize?: number;
  /** The card's Details action exposes the complete paginated block. */
  preview?: boolean;
}) {
  const [index, setIndex] = useState(0);
  const menu = useContextMenu<OverviewRow>();
  const pages = Math.max(1, Math.ceil(block.rows.length / pageSize));
  const page = preview ? 0 : Math.min(index, pages - 1);
  return (
    <section className="overview-rows" aria-label={block.title}>
      <div aria-live="polite">
        {block.rows.slice(page * pageSize, (page + 1) * pageSize).map((row) => (
          <OverviewRowView
            key={row.id}
            row={row}
            busy={busy}
            onAction={onAction}
            onContextMenu={menu.onContextMenu(row)}
          />
        ))}
      </div>
      <ContextMenu menu={menu} label={`Actions for ${menu.target?.text ?? ""}`}>
        {menu.target && (
          <OverviewRowMenuItems
            row={menu.target}
            busy={busy}
            onAction={onAction}
          />
        )}
      </ContextMenu>
      {!preview && pages > 1 && (
        <nav
          className="overview-pagination"
          aria-label={`${block.title} pages`}
        >
          <span>
            {page * pageSize + 1}–
            {Math.min((page + 1) * pageSize, block.rows.length)} of{" "}
            {block.rows.length}
          </span>
          <IconButton
            size="sm"
            label={`Previous ${block.title.toLowerCase()}`}
            disabled={page === 0}
            onClick={() => setIndex(page - 1)}
          >
            <Icon name="arrow-left" />
          </IconButton>
          <IconButton
            size="sm"
            label={`Next ${block.title.toLowerCase()}`}
            disabled={page + 1 === pages}
            onClick={() => setIndex(page + 1)}
          >
            <Icon name="arrow" />
          </IconButton>
        </nav>
      )}
    </section>
  );
}
