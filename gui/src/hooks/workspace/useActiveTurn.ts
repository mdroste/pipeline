import { useCallback, useRef, useState } from "react";
import type {
  ActiveTurn,
  WorkbenchEvent,
} from "../../lib/workbench/runtimeTypes";

/** Events after which the host's running turns may have changed. */
const TURN_EVENTS = new Set([
  "activeTurnChanged",
  "turnStarted",
  "turnCompleted",
  "connectionClosed",
]);

// Several events can report the same change. Keep the last list when every
// field of these flat records still matches, in the same order.
function sameTurns(previous: ActiveTurn[] | undefined, turns: ActiveTurn[]) {
  return (
    previous?.length === turns.length &&
    previous.every((old, index) => {
      const next = turns[index];
      if (old === next) return true;
      const keys = Object.keys(old) as (keyof ActiveTurn)[];
      return (
        keys.length === Object.keys(next).length &&
        keys.every((key) => Object.hasOwn(next, key) && old[key] === next[key])
      );
    })
  );
}

/** The running turn of one conversation, if it has one. */
export const turnIn = (
  turns: readonly ActiveTurn[] | null | undefined,
  sessionId: string | null | undefined,
) =>
  sessionId
    ? (turns?.find((turn) => turn.sessionId === sessionId) ?? null)
    : null;

/**
 * Every running turn, one for each busy conversation. The host owns them, so
 * they survive every page change: a consumer reads them after subscribing to
 * `workbench:event`, then passes each event to `observeActiveTurn`. Undefined
 * means not read yet.
 */
export function useActiveTurn(read: () => Promise<ActiveTurn[]>) {
  const [activeTurns, setActiveTurns] = useState<ActiveTurn[] | undefined>(
    undefined,
  );
  const lastRequest = useRef(0);
  const lastApplied = useRef(0);
  /** Resolves to undefined when the host could not be asked. */
  const refreshActiveTurn = useCallback(async () => {
    const request = ++lastRequest.current;
    let turns: ActiveTurn[];
    try {
      turns = (await read()) ?? [];
    } catch {
      return undefined;
    }
    // Answers may overtake each other. Every one that is newer than the last
    // applied still lands, so a caller's answer is on screen when it returns.
    if (request > lastApplied.current) {
      lastApplied.current = request;
      setActiveTurns((old) => (sameTurns(old, turns) ? old : turns));
    }
    return turns;
  }, [read]);
  const observeActiveTurn = useCallback(
    (event: WorkbenchEvent) => {
      if (TURN_EVENTS.has(event.kind)) void refreshActiveTurn();
    },
    [refreshActiveTurn],
  );
  return { activeTurns, refreshActiveTurn, observeActiveTurn };
}
