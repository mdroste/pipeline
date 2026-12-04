import type { WorkbenchEvent } from "./workbench/runtimeTypes";
/**
 * Unresolved requests by runtime connection and id, with the conversation each
 * one waits in. Codex, Claude and API runtimes run side by side with disjoint
 * epochs, so one connection closing clears only its own requests, and equal ids
 * from two runtimes stay apart. Returns `current` itself when the event changes
 * nothing, because this runs on every streamed token and a new map would
 * re-render the app shell each time.
 */
export function pendingRequestSessions(
  current: ReadonlyMap<string, string | null>,
  event: WorkbenchEvent,
): ReadonlyMap<string, string | null> {
  if (event.kind === "connectionClosed") {
    const closed = [...current.keys()].filter(
      (key) => requestEpoch(key) === event.epoch,
    );
    if (!closed.length) return current;
    const next = new Map(current);
    for (const key of closed) next.delete(key);
    return next;
  }
  if (event.requestId === undefined || event.requestId === null) return current;
  const id = JSON.stringify([event.epoch, event.requestId]);
  if (event.kind === "serverRequest") {
    const session = event.sessionId ?? null;
    if (current.has(id) && current.get(id) === session) return current;
    return new Map(current).set(id, session);
  }
  if (event.kind === "serverRequestResolved" && current.has(id)) {
    const next = new Map(current);
    next.delete(id);
    return next;
  }
  return current;
}

function requestEpoch(key: string): unknown {
  try {
    return (JSON.parse(key) as unknown[])[0];
  } catch {
    return undefined;
  }
}
