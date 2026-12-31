// The queue: messages written while a response runs, or queued for later, shown
// as muted lines above the message box until they are sent. Send now adds one to the response
// that is running, where the connection allows it, and sends it on its own
// otherwise. Edit puts a message back in the box; Remove takes it out of the
// queue. Its ⋯ menu moves it, reviews what it goes out with, and copies it.
import { useEffect, useState } from "react";
import type useQueuedMessages from "../../hooks/workspace/useQueuedMessages";
import { copyText } from "../../lib/clipboard";
import type { Followup, FollowupContextReview } from "../../lib/programClient";
import Button from "../../ui/Button";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import { MenuGroups, MenuItem } from "../../ui/Menu";
import WorkspaceMenu from "../WorkspaceMenu";
import {
  QueuedMessageDetails,
  QueuedMessageReview,
  refusal,
} from "./QueuedMessageDialogs";

const UNCONFIRMED =
  "Not confirmed. Check the conversation before sending it again.";

/** What a waiting message waits for. */
function status(row: Followup, name: string, busy: boolean, working: boolean) {
  if (
    row.state === "attention" ||
    // The host is still at work on one it sends by itself.
    (row.state === "dispatching" && !busy && !working && !row.automatic)
  )
    return UNCONFIRMED;
  if (row.state !== "queued") return "Sending…";
  if (busy && row.automatic) return `Queued, sends when ${name} finishes`;
  const refused = refusal(row);
  if (refused) return `Queued. Not sent: ${refused}`;
  return row.held ? "Queued. Not sent because the answer stopped." : "Queued";
}

export default function QueuedMessages({
  queue,
  name,
  busy,
  workspaceId,
  modelName,
  onEdit,
  onCopyToDraft,
}: {
  queue: ReturnType<typeof useQueuedMessages>;
  /** Who answers next, as the transcript names it. */
  name: string;
  busy: boolean;
  /** The project whose sources the messages use. */
  workspaceId: string | null | undefined;
  modelName: (id: string) => string;
  /** Takes the message out of the queue and puts it back in the box. */
  onEdit: (row: Followup) => void;
  /** Adds the message's text to the box and leaves it in the queue. */
  onCopyToDraft: (row: Followup) => void;
}) {
  const { rows, added, working } = queue;
  const menu = useContextMenu<Followup>();
  const [detailsId, setDetailsId] = useState<string | null>(null);
  const [review, setReview] = useState<FollowupContextReview | null>(null);
  const target = rows.find((row) => row.id === menu.target?.id);
  const details = rows.find((row) => row.id === detailsId);
  const reviewed =
    review &&
    rows.find(
      (row) =>
        row.id === review.id &&
        row.revision === review.revision &&
        row.state === "queued",
    );
  // A message that was sent, removed or changed takes its open dialog with it.
  useEffect(() => {
    if (detailsId && !details) setDetailsId(null);
    if (review && !reviewed) setReview(null);
  }, [detailsId, details, review, reviewed]);
  if (!rows.length && !added.length) return null;

  const waiting = rows.filter((row) => row.state === "queued");
  const label = (row: Followup) => status(row, name, busy, working);
  /** The row's own buttons, which a right-click offers too. */
  const buttons = (row: Followup) => {
    if (label(row) === UNCONFIRMED)
      return [{ label: "Dismiss", run: () => void queue.dismiss(row) }];
    if (row.state !== "queued") return [];
    return [
      ...(queue.sendable
        ? [{ label: "Send now", run: () => void queue.sendNow(row) }]
        : []),
      { label: "Edit", run: () => onEdit(row) },
      { label: "Remove", run: () => void queue.cancel(row) },
    ];
  };
  const more = (row: Followup) => {
    const place = waiting.findIndex((other) => other.id === row.id);
    const movable = place >= 0 && waiting.length > 1;
    return [
      [
        place >= 0 && (
          <MenuItem
            disabled={working || busy}
            onSelect={() => void queue.review(row).then(setReview)}
          >
            Review sources before sending…
          </MenuItem>
        ),
        label(row) === UNCONFIRMED && (
          <MenuItem disabled={working} onSelect={() => void queue.check(row)}>
            Check message status
          </MenuItem>
        ),
      ],
      [
        movable && (
          <MenuItem
            disabled={working || place === 0}
            onSelect={() => void queue.move(row, "up")}
          >
            Move up
          </MenuItem>
        ),
        movable && (
          <MenuItem
            disabled={working || place === waiting.length - 1}
            onSelect={() => void queue.move(row, "down")}
          >
            Move down
          </MenuItem>
        ),
      ],
      [
        <MenuItem onSelect={() => onCopyToDraft(row)}>
          Copy to message box
        </MenuItem>,
        <MenuItem onSelect={() => void copyText(row.request.text, "message")}>
          Copy message
        </MenuItem>,
      ],
      [<MenuItem onSelect={() => setDetailsId(row.id)}>Details…</MenuItem>],
    ];
  };
  return (
    <>
      <ul className="workspace-queued" aria-label="Queued messages">
        {added.map((row) => (
          <li key={row.id} className="workspace-queued-row" data-sent>
            <p className="workspace-queued-text">{row.request.text}</p>
            <span className="workspace-queued-status" role="status">
              Sent to {name}
            </span>
          </li>
        ))}
        {rows.map((row) => (
          <li
            key={row.id}
            className="workspace-queued-row"
            onContextMenu={menu.onContextMenu(row)}
            onKeyDown={(event) => menu.onMenuKey(row, event)}
          >
            <p className="workspace-queued-text">{row.request.text}</p>
            <span className="workspace-queued-status">{label(row)}</span>
            <span className="workspace-queued-actions">
              {buttons(row).map((button) => (
                <Button
                  key={button.label}
                  size="sm"
                  variant="quiet"
                  disabled={working}
                  onClick={button.run}
                >
                  {button.label}
                </Button>
              ))}
              <WorkspaceMenu size="sm" label="More actions">
                <MenuGroups groups={more(row)} />
              </WorkspaceMenu>
            </span>
          </li>
        ))}
      </ul>
      <ContextMenu menu={menu} label="Queued message actions">
        {target && (
          <MenuGroups
            groups={[
              buttons(target).map((button) => (
                <MenuItem
                  key={button.label}
                  disabled={working}
                  onSelect={button.run}
                >
                  {button.label}
                </MenuItem>
              )),
              ...more(target),
            ]}
          />
        )}
      </ContextMenu>
      {details && (
        <QueuedMessageDetails
          row={details}
          status={label(details)}
          workspaceId={workspaceId}
          modelName={modelName}
          onClose={() => setDetailsId(null)}
        />
      )}
      {review && reviewed && (
        <QueuedMessageReview
          row={reviewed}
          review={review}
          workspaceId={workspaceId}
          modelName={modelName}
          disabled={working || busy}
          onUpdate={() => void queue.update(review).then(() => setReview(null))}
          onClose={() => setReview(null)}
        />
      )}
    </>
  );
}
