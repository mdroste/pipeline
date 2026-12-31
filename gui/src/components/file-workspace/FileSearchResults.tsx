// Pieces of the folder tree's search: the lock mark beside a protected file,
// and the list of matches found inside files. FileBrowser owns the search and
// passes the selection, menu and open actions in.
import type {
  FileSearchMatch,
  FileSearchResult,
} from "../../lib/fileWorkspaceClient";
import { plural } from "../../lib/format";
import { Tooltip, isContextMenuKey } from "../../ui";
import { Icon } from "../../ui/icons";

export type Protection = { direct?: string; folder?: string };
export function lockDescription({ direct, folder }: Protection) {
  if (folder) return "Locked by folder " + folder;
  if (direct) return "Locked";
}
export function LockMark({
  description,
  tooltip = true,
}: {
  description?: string;
  /** False where the row’s own tooltip says it. */
  tooltip?: boolean;
}) {
  if (!description) return null;
  return (
    <Tooltip label={tooltip && description}>
      {/* An empty title keeps the row’s from showing as well. */}
      <span
        className="file-lock-mark"
        role="img"
        aria-label={description}
        title={tooltip ? "" : undefined}
      >
        <Icon size="sm" name="lock" />
      </span>
    </Tooltip>
  );
}

export default function SearchResults({
  result,
  selected,
  onModifiedClick,
  onSelectionKey,
  protection,
  onOpen,
  onMenu,
}: {
  result: FileSearchResult;
  selected?: Set<string>;
  onModifiedClick: (path: string, e: React.MouseEvent<HTMLElement>) => boolean;
  onSelectionKey: (path: string, e: React.KeyboardEvent) => boolean;
  protection: (path: string) => Protection;
  onOpen: (match: FileSearchMatch) => void;
  onMenu: (
    path: string,
    from: HTMLElement,
    point: { x: number; y: number } | null,
  ) => void;
}) {
  // Online-only files are counted among the skipped ones too.
  const onlineOnly = result.onlineOnlyFiles;
  const skipped = Math.max(0, result.skippedFiles - onlineOnly);
  return (
    <div className="file-browser-results">
      <p role="status" className="file-status">
        {result.matches.length
          ? `${
              result.truncated
                ? `${result.matches.length.toLocaleString()}+ matches`
                : plural(result.matches.length, "match", "matches")
            } in ${plural(result.searchedFiles, "file")}`
          : `No matches in ${plural(result.searchedFiles, "file")}`}
        {skipped ? ` · ${plural(skipped, "file")} skipped` : ""}
      </p>
      {onlineOnly > 0 && (
        <p className="file-status">
          {onlineOnly === 1
            ? "1 online-only file was not searched. Make it available offline to include it."
            : `${onlineOnly.toLocaleString()} online-only files were not searched. Make them available offline to include them.`}
        </p>
      )}
      <ul aria-label="Search results">
        {result.matches.map((match, index) => {
          const status = lockDescription(protection(match.path));
          return (
            <li key={index}>
              <Tooltip
                label={status ? `${match.path} · ${status}` : match.path}
              >
                <button
                  aria-pressed={selected?.has(match.path)}
                  onClick={(event) => {
                    if (!onModifiedClick(match.path, event)) onOpen(match);
                  }}
                  onContextMenu={(event) => {
                    event.preventDefault();
                    onMenu(match.path, event.currentTarget, {
                      x: event.clientX,
                      y: event.clientY,
                    });
                  }}
                  onKeyDown={(event) => {
                    if (
                      onSelectionKey(match.path, event) ||
                      !isContextMenuKey(event)
                    )
                      return;
                    event.preventDefault();
                    onMenu(match.path, event.currentTarget, null);
                  }}
                >
                  <span>
                    {match.path}:{match.line}{" "}
                    <LockMark description={status} tooltip={false} />
                  </span>
                  <code>{match.text}</code>
                </button>
              </Tooltip>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
