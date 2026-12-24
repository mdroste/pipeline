// Messages written while a response runs, shown as muted lines above the
// message box until they are sent. Send now adds one to the response that is
// running, where the connection allows it, and sends it on its own otherwise.
// Edit puts a message back in the box; Remove takes it out of the queue.
import Button from "../../ui/Button";
import type { Followup } from "../../lib/programClient";

/** A queue state in the researcher's words. */
export function queuedStateLabel(state: string): string {
  switch (state) {
    case "queued":
      return "Queued";
    case "dispatching":
    case "running":
      return "Sending";
    case "attention":
      return "Not confirmed";
    case "completed":
      return "Sent";
    case "failed":
      return "Not sent";
    case "cancelled":
      return "Cancelled";
    default:
      return state;
  }
}

/** Why the last attempt to send a message was refused, if it was. */
function refusal(row: Followup): string | null {
  const attempt = (
    row.result as {
      lastAttempt?: { notSent?: boolean; error?: { message?: unknown } };
    } | null
  )?.lastAttempt;
  const message = attempt?.notSent ? attempt.error?.message : null;
  return typeof message === "string"
    ? message.replace(/^task_busy: /, "")
    : null;
}

/** What a waiting message waits for. */
function status(row: Followup, name: string, busy: boolean, working: boolean) {
  if (
    row.state === "attention" ||
    // The host is still at work on one it sends by itself.
    (row.state === "dispatching" && !busy && !working && !row.automatic)
  )
    return "Not confirmed. Check the conversation before sending it again.";
  if (row.state !== "queued") return "Sending…";
  if (busy && row.automatic) return `Queued, sends when ${name} finishes`;
  const refused = refusal(row);
  if (refused) return `Queued. Not sent: ${refused}`;
  return row.held ? "Queued. Not sent because the response stopped." : "Queued";
}

export default function QueuedMessages({
  rows,
  added,
  name,
  busy,
  working,
  sendable,
  onEdit,
  onCancel,
  onSendNow,
  onDismiss,
}: {
  rows: Followup[];
  /** Messages the running response has taken; the transcript has them later. */
  added: Followup[];
  /** Who answers next, as the transcript names it. */
  name: string;
  busy: boolean;
  working: boolean;
  /** Whether Send now is possible: nothing is running, or it can join. */
  sendable: boolean;
  onEdit: (row: Followup) => void;
  onCancel: (row: Followup) => void;
  onSendNow: (row: Followup) => void;
  onDismiss: (row: Followup) => void;
}) {
  if (!rows.length && !added.length) return null;
  return (
    <ul className="workspace-queued" aria-label="Queued messages">
      {added.map((row) => (
        <li key={row.id} className="workspace-queued-row" data-sent>
          <p className="workspace-queued-text">{row.request.text}</p>
          <span className="workspace-queued-status" role="status">
            Sent to {name}
          </span>
        </li>
      ))}
      {rows.map((row) => {
        const queued = row.state === "queued";
        const label = status(row, name, busy, working);
        return (
          <li key={row.id} className="workspace-queued-row">
            <p className="workspace-queued-text">{row.request.text}</p>
            <span className="workspace-queued-status">{label}</span>
            {queued && (
              <span className="workspace-queued-actions">
                {sendable && (
                  <Button
                    size="sm"
                    variant="quiet"
                    disabled={working}
                    onClick={() => onSendNow(row)}
                  >
                    Send now
                  </Button>
                )}
                <Button
                  size="sm"
                  variant="quiet"
                  disabled={working}
                  onClick={() => onEdit(row)}
                >
                  Edit
                </Button>
                <Button
                  size="sm"
                  variant="quiet"
                  disabled={working}
                  onClick={() => onCancel(row)}
                >
                  Remove
                </Button>
              </span>
            )}
            {label.startsWith("Not confirmed") && (
              <Button
                size="sm"
                variant="quiet"
                disabled={working}
                onClick={() => onDismiss(row)}
              >
                Dismiss
              </Button>
            )}
          </li>
        );
      })}
    </ul>
  );
}
