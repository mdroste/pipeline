import { useEffect, useRef, useState } from "react";
import { operation } from "../../lib/deskClient";
import { programClient, type Followup } from "../../lib/programClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type { ConversationTurn } from "../../lib/workbench/sessionTypes";

/** States of a queued message that is not finished yet. */
const PENDING = new Set(["queued", "dispatching", "running", "attention"]);

export interface QueueOptions {
  /** Whether the response now running can take a message before it ends. */
  joinable?: boolean;
  /** The model and thinking the queued message will use. */
  model: string;
  effort: string;
  /** Marks the conversation as sending while a queued message goes out. */
  onDispatch: (sending: boolean) => void;
  /** Reloads the conversation after a queued message was sent. */
  onRefresh: () => Promise<void>;
  onError: (message: string) => void;
}

const same = (row: Followup) => (other: Followup) => other.id === row.id;
const pendingRows = (rows: unknown): Followup[] =>
  Array.isArray(rows)
    ? (rows as Followup[]).filter((row) => PENDING.has(row.state))
    : [];

/**
 * Messages written while a response runs. They are saved in the conversation's
 * follow-up queue (`workbench/programs/followups.rs`), the same one the
 * Activity panel lists, which is read only once a response runs. A message
 * queued here goes out once, when the response it waited for completes; one
 * queued earlier, or held back because that response failed or was stopped,
 * waits for Send now. While a response runs, Send now adds the message to it
 * instead. An uncertain send is never retried.
 */
export default function useQueuedMessages({
  sessionId,
  busy,
  turns,
  options,
}: {
  sessionId: string | undefined;
  /** A response is running or being sent in this conversation. */
  busy: boolean;
  /** The conversation's saved turns, newest first. */
  turns: readonly ConversationTurn[];
  /** Absent where messages cannot be queued. */
  options?: QueueOptions;
}) {
  const [rows, setRows] = useState<Followup[]>([]);
  const [working, setWorking] = useState(false);
  // Messages added to the response now running. The transcript is read again
  // when it ends, and shows them from then on.
  const [added, setAdded] = useState<Followup[]>([]);
  const scope = useRef(sessionId);
  scope.current = sessionId;
  // Queued from this message box since the page opened: only these go out
  // on their own, so a relaunch never sends anything by itself.
  const mine = useRef(new Set<string>());
  const latest = useRef(options);
  latest.current = options;
  // Each answer from the queue replaces the list; an older read never
  // replaces a newer answer.
  const version = useRef(0);
  const accept = (session: string, list: unknown, read = ++version.current) => {
    if (scope.current === session && read === version.current)
      setRows(pendingRows(list));
  };
  // Plain chat reads nothing extra: the queue is read once a response runs
  // in the conversation, when a message could be waiting for it.
  const enabled = Boolean(options) && busy;
  const [listed, setListed] = useState<string | null>(null);
  useEffect(() => {
    setRows([]);
    setListed(null);
    setAdded([]);
  }, [sessionId]);
  const newestEnded = turns[0]?.terminalAt;
  useEffect(() => {
    if (!busy && newestEnded) setAdded([]);
  }, [busy, newestEnded]);
  useEffect(() => {
    if (!sessionId || !enabled || listed === sessionId) return;
    setListed(sessionId);
    const read = ++version.current;
    void Promise.resolve()
      .then(() =>
        programClient.queue(sessionId, { action: "list", historyOffset: 0 }),
      )
      .then((list) => accept(sessionId, list, read))
      // The queue is optional here; the Activity panel reports its errors.
      .catch(() => undefined);
  }, [sessionId, enabled, listed]);
  const run = async <T>(action: (session: string) => Promise<T>) => {
    const session = scope.current;
    if (!session || working) return null;
    setWorking(true);
    try {
      return await action(session);
    } catch (cause) {
      latest.current?.onError(workbenchErrorMessage(cause));
      // A refused action can still change the queue, so read it again.
      const read = ++version.current;
      await programClient
        .queue(session, { action: "list", historyOffset: 0 })
        .then((list) => accept(session, list, read))
        .catch(() => undefined);
      return null;
    } finally {
      setWorking(false);
    }
  };
  /** Queues `text`; resolves true once it is in the queue. */
  const enqueue = async (text: string) => {
    const settings = latest.current;
    if (!settings) return false;
    const before = new Set(rows.map((row) => row.id));
    const saved = await run(async (session) => {
      const list = await programClient.queue(session, {
        action: "enqueue",
        text,
        model: settings.model || null,
        effort: settings.effort || null,
        operationId: operation(),
      });
      const added = pendingRows(list).filter((row) => !before.has(row.id));
      for (const row of added) mine.current.add(row.id);
      accept(session, list);
      // The draft is cleared only once its message is in the queue.
      return added.length > 0;
    });
    return saved === true;
  };
  const cancel = (row: Followup) =>
    run(async (session) => {
      mine.current.delete(row.id);
      accept(
        session,
        await programClient.queue(session, {
          action: "control",
          id: row.id,
          revision: row.revision,
          control: "cancel",
        }),
      );
      return true;
    });
  const dismiss = (row: Followup) =>
    run(async (session) =>
      accept(
        session,
        await programClient.queue(session, {
          action: "control",
          id: row.id,
          revision: row.revision,
          control: "dismiss",
        }),
      ),
    );
  /** Sends a queued message now, through the queue's own checks. */
  const sendNow = (row: Followup) =>
    run(async (session) => {
      mine.current.delete(row.id);
      const settings = latest.current;
      settings?.onDispatch(true);
      try {
        accept(
          session,
          await programClient.queue(session, {
            action: "run",
            id: row.id,
            fingerprint: row.fingerprint,
          }),
        );
        await settings?.onRefresh();
      } finally {
        settings?.onDispatch(false);
      }
    });
  /** Adds a queued message to the response now running. */
  const addNow = (row: Followup) =>
    run(async (session) => {
      const list = await programClient.queue(session, {
        action: "steer",
        id: row.id,
        fingerprint: row.fingerprint,
      });
      accept(session, list);
      // An unconfirmed message stays in the list for the researcher.
      if (scope.current === session && !pendingRows(list).some(same(row)))
        setAdded((old) => [...old, row]);
    });
  // Send the next message queued here once the response it waited for has
  // completed and its turn is saved. A failed or stopped response holds it.
  const waiting = useRef(false);
  const [held, setHeld] = useState(false);
  const newest = turns[0];
  useEffect(() => {
    if (busy) {
      waiting.current = true;
      setHeld(false);
      return;
    }
    if (!waiting.current || !newest?.terminalAt) return;
    waiting.current = false;
    const next = rows.find(
      (row) => row.state === "queued" && mine.current.has(row.id),
    );
    if (!next) return;
    if (newest.state !== "completed") {
      setHeld(true);
      return;
    }
    void sendNow(next);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- sendNow reads refs
  }, [busy, newest?.id, newest?.terminalAt, newest?.state, rows]);
  useEffect(() => {
    waiting.current = false;
    setHeld(false);
  }, [sessionId]);
  return {
    rows,
    added,
    working,
    held,
    /** Whether a row goes out by itself when the response finishes. */
    automatic: (row: Followup) => mine.current.has(row.id),
    enqueue,
    cancel,
    dismiss,
    sendNow: busy ? addNow : sendNow,
    /** Whether Send now can do anything at this moment. */
    sendable: !busy || Boolean(options?.joinable),
  };
}
