// The one banner place above page content. App-wide bars (an update, a model
// usage limit, close protection, Dropbox sync, a conversation waiting for
// approval, reviews that never started) each ask for a turn with a priority, and only the most urgent one
// shows. The others wait, listed under Notices in the Activity tray, where
// choosing one shows it in place of the current banner until it goes away.

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";

/** Higher numbers show first. */
export const BANNER_PRIORITY = {
  reviewBlocked: 90,
  approvalWaiting: 80,
  closeProtection: 70,
  syncProblem: 60,
  updateFailed: 50,
  reviewsLeft: 45,
  reviewFallback: 40,
  updateReady: 35,
  updateProgress: 30,
  syncIncoming: 20,
  updateAvailable: 10,
} as const;

export interface BannerRequest {
  priority: number;
  /** A short name for the Activity tray, such as "Update available". */
  label: string;
}

interface BannerEntry extends BannerRequest {
  id: string;
}

interface BannerActions {
  set: (id: string, request: BannerRequest | null) => void;
  show: (id: string) => void;
}

interface BannerState {
  shown: string | null;
  /** Banners waiting behind the one shown, most urgent first. */
  waiting: BannerEntry[];
}

const ActionsContext = createContext<BannerActions | null>(null);
const StateContext = createContext<BannerState>({ shown: null, waiting: [] });

export function BannerSlotProvider({ children }: { children: ReactNode }) {
  const [entries, setEntries] = useState<Record<string, BannerEntry>>({});
  const [preferred, setPreferred] = useState<string | null>(null);
  const set = useCallback((id: string, request: BannerRequest | null) => {
    setEntries((current) => {
      const existing = current[id];
      if (!request) {
        if (!existing) return current;
        const { [id]: _gone, ...rest } = current;
        return rest;
      }
      if (
        existing?.priority === request.priority &&
        existing.label === request.label
      )
        return current;
      return { ...current, [id]: { id, ...request } };
    });
  }, []);
  const actions = useMemo(() => ({ set, show: setPreferred }), [set]);
  const state = useMemo<BannerState>(() => {
    const ordered = Object.values(entries).sort(
      (a, b) => b.priority - a.priority || a.id.localeCompare(b.id),
    );
    const shown =
      preferred && entries[preferred] ? preferred : (ordered[0]?.id ?? null);
    return { shown, waiting: ordered.filter((entry) => entry.id !== shown) };
  }, [entries, preferred]);
  // A chosen banner that has gone away no longer holds the place.
  useEffect(() => {
    if (preferred && !entries[preferred]) setPreferred(null);
  }, [entries, preferred]);
  return (
    <ActionsContext.Provider value={actions}>
      <StateContext.Provider value={state}>{children}</StateContext.Provider>
    </ActionsContext.Provider>
  );
}

/**
 * Ask for the banner place. Pass null when there is nothing to say. Returns
 * whether this banner is the one to draw now. Outside a provider, as in a
 * component's own tests, every banner draws.
 */
export function useBannerTurn(id: string, request: BannerRequest | null) {
  const actions = useContext(ActionsContext);
  const { shown } = useContext(StateContext);
  const priority = request?.priority;
  const label = request?.label;
  useEffect(() => {
    if (!actions) return;
    actions.set(
      id,
      priority === undefined ? null : { priority, label: label ?? "" },
    );
  }, [actions, id, priority, label]);
  useEffect(() => () => actions?.set(id, null), [actions, id]);
  if (!request) return false;
  return actions ? shown === id : true;
}

/** Banners waiting behind the shown one, and a way to show one instead. */
export function useWaitingBanners() {
  const actions = useContext(ActionsContext);
  const { waiting } = useContext(StateContext);
  return { waiting, show: actions?.show ?? (() => undefined) };
}
