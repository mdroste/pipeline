/**
 * Reads and changes the app-owned ChatGPT account. Settings shares one reader
 * between the OpenAI card's status pill and its account panel; Get started
 * uses its own while the guide is open. Polls, the account-changed event and
 * actions all read the status, and only the newest read may land, so a slow
 * one can't put back the state from before an action.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listenNative } from "../../lib/nativeEvents";
import {
  chatgptAccountClient,
  type AccountStatus,
} from "../../lib/chatgptAccountClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export interface ChatgptAccount {
  /** null until the first read lands. */
  status: AccountStatus | null;
  /** The last background read failed. */
  pollError: string | null;
  /** What to show: a failed action, a failed read, the account's own error, or
   *  why the last sign-in failed. */
  error: string | null;
  busy: boolean;
  signedIn: boolean;
  /** Changes whenever a different account, or a new connection epoch, appears. */
  identity: string | null;
  /** Reads the status now; rejects when this read fails. */
  refresh: () => Promise<void>;
  /** Reads the status now and records a failure as `pollError`. */
  poll: () => void;
  /** Runs an account action, then reads the status again. */
  act: (action: () => Promise<unknown>) => Promise<void>;
  /** Whether results that began under `identity` still apply. */
  isCurrent: (identity: string | null) => boolean;
}

export default function useChatgptAccount({
  onAccountChange,
  onStatusChange,
  enabled = true,
}: {
  onAccountChange?: () => void;
  onStatusChange?: () => void;
  /** A disabled reader neither polls nor listens. */
  enabled?: boolean;
} = {}): ChatgptAccount {
  const [status, setStatus] = useState<AccountStatus | null>(null);
  const [busy, setBusy] = useState(false);
  // A poll reports only the account's state, so its success must not erase what
  // went wrong with something the researcher asked for.
  const [pollError, setPollError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const identityRef = useRef<string | null>(null);
  const readiness = useRef<string | null>(null);
  const mounted = useRef(true);
  const requests = useRef(0);

  const refresh = useCallback(async () => {
    const request = ++requests.current;
    let next: AccountStatus;
    try {
      next = await chatgptAccountClient.status();
    } catch (e) {
      if (request === requests.current) throw e;
      return;
    }
    if (mounted.current && request === requests.current) {
      setStatus(next);
      setPollError(null);
    }
  }, []);

  const poll = useCallback(
    () =>
      void refresh().catch((e) => {
        if (mounted.current) setPollError(workbenchErrorMessage(e));
      }),
    [refresh],
  );

  useEffect(() => {
    if (!enabled) return;
    mounted.current = true;
    poll();
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") poll();
    }, 5000);
    // This effect's own flag: under StrictMode a second setup has already set
    // `mounted` again by the time the first listener arrives.
    let live = true;
    let dispose: (() => void) | undefined;
    void listenNative("chatgpt:account-changed", poll).then((stop) => {
      if (live) dispose = stop;
      else stop();
    });
    return () => {
      live = false;
      mounted.current = false;
      window.clearInterval(timer);
      dispose?.();
    };
  }, [poll, enabled]);

  const identity = useMemo(
    () => (status ? JSON.stringify([status.epoch, status.account]) : null),
    [status],
  );
  useEffect(() => {
    if (!status) return;
    if (identityRef.current !== identity) {
      if (identityRef.current !== null) onAccountChange?.();
      identityRef.current = identity;
    }
    const ready = JSON.stringify([
      identity,
      status.loginInProgress,
      status.existingAccounts,
    ]);
    if (readiness.current !== ready) {
      readiness.current = ready;
      onStatusChange?.();
    }
  }, [status, identity, onAccountChange, onStatusChange]);

  const act = useCallback(
    async (action: () => Promise<unknown>) => {
      setBusy(true);
      setActionError(null);
      try {
        await action();
        await refresh();
      } catch (e) {
        setActionError(workbenchErrorMessage(e));
      } finally {
        setBusy(false);
      }
    },
    [refresh],
  );

  const isCurrent = useCallback(
    (expected: string | null) =>
      mounted.current && identityRef.current === expected,
    [],
  );

  return {
    status,
    pollError,
    error:
      actionError || pollError || status?.error || status?.signInError || null,
    busy,
    signedIn: status?.account.status === "chatgpt",
    identity,
    refresh,
    poll,
    act,
    isCurrent,
  };
}
