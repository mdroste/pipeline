import {
  memo,
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
} from "react";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import { MenuGroups, MenuItem } from "../../ui/Menu";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { copyText as copyWithNotice } from "../../lib/clipboard";
import {
  displayLine,
  fmtClock,
  isError,
  lineLabel,
  logLineClass,
  mixesCalls,
} from "../../lib/consolePresentation";
import type { LogEntry } from "../../lib/reviewRuntimeTypes";

/**
 * One line. Memoized: a flush that appends lines, or a parent's clock tick,
 * leaves unchanged lines alone. Its output depends only on these props.
 */
const LogLine = memo(function LogLine({
  entry,
  name,
  timestamps,
  onContextMenu,
  onMenuKey,
  copy,
}: {
  entry: LogEntry;
  /** The call that wrote the line, when the view mixes calls. */
  name: string;
  timestamps: boolean;
  onContextMenu: (target: LogEntry) => (event: MouseEvent<HTMLElement>) => void;
  onMenuKey: (target: LogEntry, event: KeyboardEvent<HTMLElement>) => boolean;
  copy: (text: string) => void;
}) {
  return (
    <span
      data-error={isError(entry) ? "1" : undefined}
      className={`group flex gap-2 ${logLineClass(entry)}`}
      onContextMenu={onContextMenu(entry)}
      onKeyDown={(event) => onMenuKey(entry, event)}
    >
      {timestamps && (
        <span className="shrink-0 select-none text-ink-muted">
          {fmtClock(entry.t)}
        </span>
      )}
      <span className="flex-1 min-w-0">
        {name && <span className="text-ink-muted">{name} · </span>}
        {entry.line}
      </span>
      <IconButton
        label="Copy this line"
        size="sm"
        onClick={() => copy(name ? `${name} · ${entry.line}` : entry.line)}
        className="opacity-0 focus:opacity-100 group-hover:opacity-100"
      >
        <Icon name="copy" className="h-3.5 w-3.5" />
      </IconButton>
    </span>
  );
});

/**
 * Log lines as the console draws them: coloured by level, with optional
 * clock times and a copy button per line. When the lines come from more than
 * one call, each starts with its call's name. Errors carry `data-error` so a
 * view can scroll to the first one. Right-click a line to copy it, or every
 * line the view shows.
 */
export default function LogLines({
  lines,
  firstKey = 0,
  labelled: labelledView,
  timestamps,
  copyText,
  allText,
  children,
}: {
  lines: LogEntry[];
  /** The index of the first line in the whole list, for stable keys. */
  firstKey?: number;
  /** Name each line's call; by default, when these lines mix calls. */
  labelled?: boolean;
  timestamps: boolean;
  copyText: (text: string) => Promise<boolean> | void;
  /** The text the view's own Copy button takes, for "Copy all lines". */
  allText?: () => string;
  children?: ReactNode;
}) {
  const menu = useContextMenu<LogEntry>();
  const target = menu.target;
  const labelled = useMemo(
    () => labelledView ?? mixesCalls(lines),
    [labelledView, lines],
  );
  // A stable copy action for the memoized lines that calls the latest
  // `copyText`, as a handler made during the last render would.
  const latestCopy = useRef(copyText);
  useLayoutEffect(() => {
    latestCopy.current = copyText;
  });
  const copy = useCallback((text: string) => {
    void latestCopy.current(text);
  }, []);
  return (
    <>
      <pre className="font-mono text-xs leading-relaxed whitespace-pre-wrap">
        {lines.map((entry, i) => (
          <LogLine
            key={firstKey + i}
            entry={entry}
            name={labelled ? lineLabel(entry) : ""}
            timestamps={timestamps}
            onContextMenu={menu.onContextMenu}
            onMenuKey={menu.onMenuKey}
            copy={copy}
          />
        ))}
        {children}
      </pre>
      <ContextMenu menu={menu} label="Log line actions">
        {target && (
          <MenuGroups
            groups={[
              [
                <MenuItem
                  onSelect={() =>
                    void copyWithNotice(displayLine(target, labelled), "line")
                  }
                >
                  Copy line
                </MenuItem>,
                allText && (
                  <MenuItem
                    onSelect={() => void copyWithNotice(allText(), "lines")}
                  >
                    Copy all lines
                  </MenuItem>
                ),
              ],
            ]}
          />
        )}
      </ContextMenu>
    </>
  );
}
