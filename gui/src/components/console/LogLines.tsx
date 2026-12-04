import type { ReactNode } from "react";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import { fmtClock, isError, logLineClass } from "../../lib/consolePresentation";
import type { LogEntry } from "../../lib/reviewRuntimeTypes";

/**
 * Log lines as the console draws them: coloured by level, with optional
 * clock times and a copy button per line. Errors carry `data-error` so a
 * view can scroll to the first one.
 */
export default function LogLines({
  lines,
  firstKey = 0,
  timestamps,
  copyText,
  children,
}: {
  lines: LogEntry[];
  /** The index of the first line in the whole list, for stable keys. */
  firstKey?: number;
  timestamps: boolean;
  copyText: (text: string) => Promise<boolean> | void;
  children?: ReactNode;
}) {
  return (
    <pre className="font-mono text-xs leading-relaxed whitespace-pre-wrap">
      {lines.map((entry, i) => (
        <span
          key={firstKey + i}
          data-error={isError(entry) ? "1" : undefined}
          className={`group flex gap-2 ${logLineClass(entry)}`}
        >
          {timestamps && (
            <span className="shrink-0 select-none text-gray-400 dark:text-gray-600">
              {fmtClock(entry.t)}
            </span>
          )}
          <span className="flex-1 min-w-0">{entry.line}</span>
          <IconButton
            label="Copy this line"
            size="sm"
            onClick={() => void copyText(entry.line)}
            className="opacity-0 focus:opacity-100 group-hover:opacity-100"
          >
            <Icon name="copy" className="h-3.5 w-3.5" />
          </IconButton>
        </span>
      ))}
      {children}
    </pre>
  );
}
