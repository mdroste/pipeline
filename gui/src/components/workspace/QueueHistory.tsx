// Queue history: the queued messages that have left the queue. It lists the
// ones that were sent, that got no answer, or that were removed, newest first,
// a hundred at a time. Messages still waiting are above the message box, which
// is the only place that changes them.
import { useCallback, useEffect, useRef, useState } from "react";
import { copyText } from "../../lib/clipboard";
import { programClient, type Followup } from "../../lib/programClient";
import { couldnt, workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import EmptyState from "../../ui/EmptyState";
import { MenuGroups, MenuItem } from "../../ui/Menu";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
import WorkspaceMenu from "../WorkspaceMenu";
import { QueuedMessageDetails } from "./QueuedMessageDialogs";

const PAGE = 100;
/** Waiting or unconfirmed, so it is above the message box. */
const IN_QUEUE = new Set(["queued", "dispatching", "attention"]);

/** What became of a message, in the researcher's words. */
function outcome(row: Followup): string {
  const result = row.result as {
    receipt?: { state?: string } | null;
    notice?: unknown;
  } | null;
  switch (row.state) {
    case "running":
      return "Sent. The answer is on its way.";
    case "completed":
      return "Sent";
    case "failed":
      return ["interrupted", "cancelled"].includes(result?.receipt?.state ?? "")
        ? "Sent. The answer was stopped."
        : "Sent. The answer failed.";
    default:
      // Only a dismissed message keeps the note about an uncertain send.
      return result?.notice
        ? "Dismissed without confirmation that it was sent"
        : "Removed from queue";
  }
}

/** Text left in the message field this pane once had. It may repeat a message
 *  that was sent, since a queued one could be copied there. */
const unsentKey = (sessionId: string) => `pipeline.nextFollowup.${sessionId}`;
function readUnsent(sessionId: string) {
  try {
    return localStorage.getItem(unsentKey(sessionId)) ?? "";
  } catch {
    return "";
  }
}

export default function QueueHistory({
  sessionId,
  workspaceId,
  revision,
  running,
  modelName,
  onCopyToDraft,
  onRefresh,
}: {
  sessionId: string;
  workspaceId: string | null | undefined;
  /** Goes up each time the host changes this conversation's queue. */
  revision: number;
  /** An answer is running; the list is read again when it ends. */
  running: boolean;
  modelName: (id: string) => string;
  /** Adds text to the message box. Absent while nothing can be written. */
  onCopyToDraft?: (text: string) => void;
  /** Reloads the conversation after a status check. */
  onRefresh: () => Promise<void>;
}) {
  const [offset, setOffset] = useState(0);
  const [rows, setRows] = useState<Followup[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [checking, setChecking] = useState(false);
  const [detailsId, setDetailsId] = useState<string | null>(null);
  const [unsent, setUnsent] = useState(() => readUnsent(sessionId));
  const menu = useContextMenu<Followup>();
  // An older read never replaces a newer answer.
  const version = useRef(0);
  const read = useCallback(async () => {
    const at = ++version.current;
    try {
      const list = await programClient.queue(sessionId, {
        action: "list",
        historyOffset: offset,
      });
      if (at !== version.current) return;
      setRows(
        list.filter(
          (row) =>
            !IN_QUEUE.has(row.state) &&
            // Each page lists it, whatever the offset.
            (row.state !== "running" || offset === 0),
        ),
      );
      setError(null);
    } catch (cause) {
      if (at === version.current)
        setError(couldnt("load the queue history", cause));
    }
  }, [sessionId, offset]);
  useEffect(() => {
    void read();
    return () => {
      version.current += 1;
    };
  }, [read, revision, running]);
  const check = async (row: Followup) => {
    if (checking) return;
    setChecking(true);
    try {
      await programClient.queue(sessionId, { action: "reconcile", id: row.id });
      await onRefresh();
      await read();
    } catch (cause) {
      setError(workbenchErrorMessage(cause));
    } finally {
      setChecking(false);
    }
  };
  const items = (row: Followup) => (
    <MenuGroups
      groups={[
        [
          row.state === "running" && (
            <MenuItem disabled={checking} onSelect={() => void check(row)}>
              Check message status
            </MenuItem>
          ),
          onCopyToDraft && (
            <MenuItem onSelect={() => onCopyToDraft(row.request.text)}>
              Copy to message box
            </MenuItem>
          ),
          <MenuItem onSelect={() => void copyText(row.request.text, "message")}>
            Copy message
          </MenuItem>,
        ],
        [<MenuItem onSelect={() => setDetailsId(row.id)}>Details…</MenuItem>],
      ]}
    />
  );
  const details = rows?.find((row) => row.id === detailsId);
  // A full page may have more behind it.
  const ended = rows?.filter((row) => row.state !== "running").length ?? 0;
  return (
    <>
      {error && (
        <Notice
          tone="error"
          role="alert"
          className="mb-3"
          action={
            <Button size="sm" onClick={() => void read()}>
              Retry
            </Button>
          }
        >
          {error}
        </Notice>
      )}
      {unsent && (
        <Notice
          className="mb-3"
          title="You left this text in the message field that was here."
          action={
            onCopyToDraft && (
              <Button
                size="sm"
                onClick={() => {
                  onCopyToDraft(unsent);
                  setUnsent("");
                  try {
                    localStorage.removeItem(unsentKey(sessionId));
                  } catch {
                    /* It shows again next time. */
                  }
                }}
              >
                Move to message box
              </Button>
            )
          }
        >
          <p className="max-h-40 overflow-y-auto whitespace-pre-wrap break-words">
            {unsent}
          </p>
        </Notice>
      )}
      {!rows ? (
        !error && <Spinner label="Loading the queue history…" />
      ) : rows.length ? (
        <ul>
          {rows.map((row) => (
            <li
              key={row.id}
              className="flex items-start gap-2 border-t border-line py-2 first:border-t-0"
              onContextMenu={menu.onContextMenu(row)}
              onKeyDown={(event) => menu.onMenuKey(row, event)}
            >
              <div className="min-w-0 flex-1">
                <div className="line-clamp-4 whitespace-pre-wrap break-words">
                  {row.request.text}
                </div>
                <div className="text-ui-meta text-ink-muted">
                  {outcome(row)}
                </div>
              </div>
              <WorkspaceMenu size="sm" label="More actions">
                {items(row)}
              </WorkspaceMenu>
            </li>
          ))}
        </ul>
      ) : (
        <EmptyState compact title="No messages have left the queue yet." />
      )}
      {(offset > 0 || ended >= PAGE) && (
        <div className="flex gap-2 border-t border-line pt-3">
          <Button
            size="sm"
            disabled={offset === 0}
            onClick={() => setOffset(Math.max(0, offset - PAGE))}
          >
            Newer messages
          </Button>
          <Button
            size="sm"
            disabled={ended < PAGE}
            onClick={() => setOffset(offset + PAGE)}
          >
            Older messages
          </Button>
        </div>
      )}
      <ContextMenu menu={menu} label="Queued message actions">
        {menu.target && items(menu.target)}
      </ContextMenu>
      {details && (
        <QueuedMessageDetails
          row={details}
          status={outcome(details)}
          workspaceId={workspaceId}
          modelName={modelName}
          onClose={() => setDetailsId(null)}
        />
      )}
    </>
  );
}
