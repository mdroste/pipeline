import { useEffect, useRef, useState } from "react";
import { operation } from "../../lib/deskClient";
import { programClient, type Followup } from "../../lib/programClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { fromResearcher } from "../../lib/workspaceTranscript";
import { newestTurn } from "../../lib/workspaceTurnLabels";
import type {
  ConversationTurn,
  TranscriptItem,
} from "../../lib/workbench/sessionTypes";

/** States of a queued message that is not finished yet. */
const PENDING = new Set(["queued", "dispatching", "running", "attention"]);

export interface QueueOptions {
  /** Whether the response now running can take a message before it ends. */
  joinable?: boolean;
  /** The model and thinking the queued message will use. */
  model: string;
  effort: string;
  /** Goes up each time the host changes this conversation's queue. */
  revision?: number;
  /** Reloads the conversation after a queued message was sent. */
  onRefresh: () => Promise<void>;
  onError: (message: string) => void;
}

const same = (row: Followup) => (other: Followup) => other.id === row.id;
const allRows = (rows: unknown): Followup[] =>
  Array.isArray(rows) ? (rows as Followup[]) : [];
const pendingRows = (rows: unknown) =>
  allRows(rows).filter((row) => PENDING.has(row.state));

/**
 * Messages written while a response runs. They are saved in the conversation's
 * follow-up queue (`workbench/programs/followups.rs`), the same one the
 * Activity panel lists. The host sends each one when the response it waits for
 * completes, whichever conversation is on screen, and holds them when that
 * response fails or is stopped. This page only shows the queue and passes on
 * what the researcher chooses: Send now adds a message to the response that is
 * running, or sends it on its own. An uncertain send is never retried.
 */
export default function useQueuedMessages({
  sessionId,
  busy,
  turns,
  items,
  options,
}: {
  sessionId: string | undefined;
  /** A response is running or being sent in this conversation. */
  busy: boolean;
  /** The conversation's saved turns, oldest first. */
  turns: readonly ConversationTurn[];
  items: readonly TranscriptItem[];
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
  const latest = useRef(options);
  latest.current = options;
  // Each answer from the queue replaces the list; an older read never
  // replaces a newer answer.
  const version = useRef(0);
  const accept = (session: string, list: unknown, read = ++version.current) => {
    if (scope.current === session && read === version.current)
      setRows(pendingRows(list));
  };
  const read = async (session: string) => {
    const at = ++version.current;
    // The queue is optional here; the Activity panel reports its errors.
    await Promise.resolve()
      .then(() =>
        programClient.queue(session, { action: "list", historyOffset: 0 }),
      )
      .then((list) => accept(session, list, at))
      .catch(() => undefined);
  };
  const enabled = Boolean(options);
  useEffect(() => {
    setRows([]);
    setAdded([]);
  }, [sessionId]);
  const newestEnded = newestTurn(turns)?.terminalAt;
  useEffect(() => {
    if (!busy && newestEnded) setAdded([]);
  }, [busy, newestEnded]);
  // Read once when the conversation opens, so a waiting message is always on
  // screen, and again when the host sends or holds one.
  useEffect(() => {
    if (sessionId && enabled) void read(sessionId);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- read uses refs
  }, [sessionId, enabled, options?.revision]);
  const run = async <T>(action: (session: string) => Promise<T>) => {
    const session = scope.current;
    if (!session || working) return null;
    setWorking(true);
    try {
      return await action(session);
    } catch (cause) {
      latest.current?.onError(workbenchErrorMessage(cause));
      // A refused action can still change the queue, so read it again.
      await read(session);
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
        whenDone: true,
      });
      accept(session, list);
      // The draft is cleared only once its message is in the queue.
      return pendingRows(list).some((row) => !before.has(row.id));
    });
    return saved === true;
  };
  const control = async (
    session: string,
    row: Followup,
    action: "cancel" | "dismiss",
  ) =>
    accept(
      session,
      await programClient.queue(session, {
        action: "control",
        id: row.id,
        revision: row.revision,
        control: action,
      }),
    );
  const cancel = (row: Followup) =>
    run(async (session) => {
      await control(session, row, "cancel");
      return true;
    });
  const dismiss = (row: Followup) =>
    run(async (session) => {
      if (row.state !== "dispatching") return control(session, row, "dismiss");
      // Pipeline closed while it went out. Look once more at what became of it.
      const list = allRows(
        await programClient.queue(session, { action: "reconcile", id: row.id }),
      );
      accept(session, list);
      const now = list.find(same(row));
      if (now?.state === "attention") await control(session, now, "dismiss");
    });
  /** Sends a queued message now, as a turn of its own. */
  const sendNow = (row: Followup) =>
    run(async (session) => {
      accept(
        session,
        await programClient.queue(session, {
          action: "run",
          id: row.id,
          fingerprint: row.fingerprint,
        }),
      );
      await latest.current?.onRefresh();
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
  // A message with a turn of its own is in the conversation. It stays here only
  // until the transcript on screen shows it.
  const inTranscript = (row: Followup) => {
    const turn = turns.find(
      (saved) => saved.clientSubmissionId === row.submissionId,
    );
    return items.some(
      (item) => item.turnId === turn?.id && turn && fromResearcher(item),
    );
  };
  const sent = rows.filter((row) => row.state === "running");
  return {
    rows: rows.filter((row) => row.state !== "running"),
    /** Messages the running response has, still missing from the transcript. */
    added: [
      ...(busy ? sent.filter((row) => !inTranscript(row)) : []),
      ...added,
    ],
    working,
    enqueue,
    cancel,
    dismiss,
    sendNow: busy ? addNow : sendNow,
    /** Whether Send now can do anything at this moment. */
    sendable: !busy || Boolean(options?.joinable),
  };
}
