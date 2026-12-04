import type { Dispatch, RefObject, SetStateAction } from "react";
import { runtimeClient } from "../../lib/workbench/runtimeClient";
import type { WorkbenchEvent } from "../../lib/workbench/runtimeTypes";

/** Request events that change the pending list. */
export const REQUEST_EVENT_KINDS: ReadonlySet<string> = new Set([
  "serverRequest",
  "serverRequestResolved",
  "connectionClosed",
]);

const READ_ATTEMPTS = 3;

/**
 * Replaces the pending-request list with the host's, unless a request event
 * arrived while the read was in flight: that event may be newer than the read,
 * so the list is read again. If events keep arriving, the list is left to
 * them. Resolves with the last list read.
 */
export async function readPendingRequests(
  requestEvents: RefObject<number>,
  setRequests: Dispatch<SetStateAction<WorkbenchEvent[]>>,
  live: () => boolean = () => true,
): Promise<WorkbenchEvent[]> {
  for (let attempt = 1; ; attempt += 1) {
    const seen = requestEvents.current;
    const pending = await runtimeClient.pendingRequests();
    if (!live()) return pending;
    if (requestEvents.current === seen) {
      setRequests(pending);
      return pending;
    }
    if (attempt >= READ_ATTEMPTS) return pending;
  }
}
