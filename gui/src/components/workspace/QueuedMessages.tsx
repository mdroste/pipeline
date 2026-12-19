// Messages written while a response runs, shown as muted lines above the
// message box until they are sent. Edit puts a message back in the box;
// Remove takes it out of the queue.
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

export default function QueuedMessages({
  rows,
  name,
  busy,
  held,
  working,
  automatic,
  onEdit,
  onCancel,
  onSendNow,
  onDismiss,
}: {
  rows: Followup[];
  /** Who answers next, as the transcript names it. */
  name: string;
  /** A response is running, so nothing can be sent now. */
  busy: boolean;
  /** The response stopped or failed, so a queued message waits. */
  held: boolean;
  working: boolean;
  automatic: (row: Followup) => boolean;
  onEdit: (row: Followup) => void;
  onCancel: (row: Followup) => void;
  onSendNow: (row: Followup) => void;
  onDismiss: (row: Followup) => void;
}) {
  if (!rows.length) return null;
  return (
    <ul className="workspace-queued" aria-label="Queued messages">
      {rows.map((row) => {
        const queued = row.state === "queued";
        const status = !queued
          ? row.state === "attention"
            ? "Not confirmed. Check the conversation before sending it again."
            : "Sending…"
          : busy && automatic(row)
            ? `Queued, sends when ${name} finishes`
            : held && automatic(row)
              ? "Queued. Not sent because the response stopped."
              : "Queued";
        return (
          <li key={row.id} className="workspace-queued-row">
            <p className="workspace-queued-text">{row.request.text}</p>
            <span className="workspace-queued-status">{status}</span>
            {queued && (
              <span className="workspace-queued-actions">
                {!busy && (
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
            {row.state === "attention" && (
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
