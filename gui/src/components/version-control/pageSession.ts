// What the Version control page holds, by project, for as long as the app runs.
// This outlives the page on purpose: it unmounts when the project changes tabs, as
// Open in Files does, while a commit message and a running push must both still be
// there on the way back. An action that finishes in the meantime lands here too, so
// its result or error is on the page when the researcher returns. The commit
// message also waits in storage, so it is there after a restart.
import { useCallback, useSyncExternalStore } from "react";
import type { VersionControlState } from "../../lib/versionControlClient";

export const NETWORK = {
  fetch: "Checking",
  pull: "Pulling",
  push: "Pushing",
  clone: "Cloning",
};
export type NetworkKind = keyof typeof NETWORK;

export interface PageSession {
  state: VersionControlState | null;
  /** Counts each new `state`, so what depends on it loads again. */
  stamp: number;
  message: { summary: string; description: string };
  /** The merge message last offered in the commit box. */
  offered: string;
  /** Stays on screen until the next action. */
  actionError: string;
  /** The failure's code, for one with its own next step (`GitProblem`). */
  actionErrorCode: string;
  busy: boolean;
  running: NetworkKind | null;
}

const EMPTY: PageSession = {
  state: null,
  stamp: 0,
  message: { summary: "", description: "" },
  offered: "",
  actionError: "",
  actionErrorCode: "",
  busy: false,
  running: null,
};
/** The longest commit message kept across a restart, in characters. */
const MAX_STORED_MESSAGE = 64 * 1024;
const messageKey = (workspaceId: string) =>
  `pipeline.versionControl.message.${workspaceId}`;

/** The unsent message, with the merge message it may have come from, so that one
 * goes if the merge ended while Pipeline was closed. */
function storedMessage(
  workspaceId: string,
): Pick<PageSession, "message" | "offered"> | null {
  try {
    const saved = JSON.parse(
      localStorage.getItem(messageKey(workspaceId)) ?? "null",
    ) as Record<string, unknown> | null;
    const text = (value: unknown) => (typeof value === "string" ? value : "");
    return (
      saved && {
        message: {
          summary: text(saved.summary),
          description: text(saved.description),
        },
        offered: text(saved.offered),
      }
    );
  } catch {
    return null;
  }
}

function storeMessage(
  workspaceId: string,
  { message, offered }: Pick<PageSession, "message" | "offered">,
) {
  const saved = JSON.stringify({ ...message, offered });
  try {
    if (
      (message.summary || message.description) &&
      saved.length <= MAX_STORED_MESSAGE
    )
      localStorage.setItem(messageKey(workspaceId), saved);
    else localStorage.removeItem(messageKey(workspaceId));
  } catch {
    /* Storage is full. The message still holds until Pipeline closes. */
  }
}

const sessions = new Map<string, PageSession>();
const requests = new Map<string, number>();
const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function readSession(workspaceId: string) {
  let session = sessions.get(workspaceId);
  if (!session) {
    session = { ...EMPTY, ...storedMessage(workspaceId) };
    sessions.set(workspaceId, session);
  }
  return session;
}

/** Only the newest request may set the page, so a slow refresh that started
 * before an action can't put its old state back. */
export function nextRequest(workspaceId: string) {
  const request = (requests.get(workspaceId) ?? 0) + 1;
  requests.set(workspaceId, request);
  return request;
}
export const isNewestRequest = (workspaceId: string, request: number) =>
  requests.get(workspaceId) === request;

type Change =
  Partial<PageSession> | ((current: PageSession) => Partial<PageSession>);

export function usePageSession(workspaceId: string) {
  const session = useSyncExternalStore(subscribe, () =>
    readSession(workspaceId),
  );
  const update = useCallback(
    (change: Change) => {
      const current = readSession(workspaceId);
      const patch = typeof change === "function" ? change(current) : change;
      const next = { ...current, ...patch };
      sessions.set(workspaceId, next);
      if (next.message !== current.message || next.offered !== current.offered)
        storeMessage(workspaceId, next);
      listeners.forEach((listener) => listener());
    },
    [workspaceId],
  );
  return [session, update] as const;
}
