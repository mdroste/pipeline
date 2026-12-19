// Pieces of the folder tree's search: the lock mark beside a protected file,
// and the list of matches found inside files. FileBrowser owns the search and
// passes the selection, menu and open actions in.
import type {
  FileSearchMatch,
  FileSearchResult,
} from "../../lib/fileWorkspaceClient";
import { isContextMenuKey } from "../../ui";
import { Icon } from "../../ui/icons";

export type Protection = { direct?: string; folder?: string };
export function lockDescription({ direct, folder }: Protection) {
  if (folder) return "Locked for assistants by folder · " + folder;
  if (direct) return "Locked for assistants";
}
export function LockMark({ description }: { description?: string }) {
  return description ? (
    <span
      className="file-lock-mark"
      role="img"
      aria-label={description}
      title={description}
    >
      <Icon name="lock" className="h-3.5 w-3.5" />
    </span>
  ) : null;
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
          ? `${result.matches.length}${result.truncated ? "+" : ""} matches in ${result.searchedFiles} files`
          : `No matches in ${result.searchedFiles} files`}
        {skipped
          ? ` · ${skipped} ${skipped === 1 ? "file" : "files"} skipped`
          : ""}
      </p>
      {onlineOnly > 0 && (
        <p className="file-status">
          {onlineOnly === 1
            ? "1 online-only file was not searched; make it available offline to include it."
            : `${onlineOnly} online-only files were not searched; make them available offline to include them.`}
        </p>
      )}
      <ul aria-label="Search results">
        {result.matches.map((match, index) => (
          <li key={index}>
            <button
              aria-pressed={selected?.has(match.path)}
              onClick={(event) => {
                if (!onModifiedClick(match.path, event)) onOpen(match);
              }}
              title={match.path}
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
                <LockMark
                  description={lockDescription(protection(match.path))}
                />
              </span>
              <code>{match.text}</code>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
