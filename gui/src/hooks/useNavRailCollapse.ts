import {
  useCallback,
  useEffect,
  useEffectEvent,
  useRef,
  useSyncExternalStore,
} from "react";
import { listenNative } from "../lib/nativeEvents";
import { appClient } from "../lib/appClient";
import { isMac } from "../lib/platform";

import {
  saveNavRailMode,
  setSessionFold,
  useNavRailMode,
  useSessionFold,
} from "../lib/navRailPreferences";
import { notify } from "../components/DialogService";

/** Automatic mode follows available window width on every route. */
const NAV_RAIL_NARROW_QUERY = "(max-width: 1179px)";

const narrowQuery = () =>
  typeof window.matchMedia === "function"
    ? window.matchMedia(NAV_RAIL_NARROW_QUERY)
    : null;

function subscribeNarrow(notify: () => void) {
  const query = narrowQuery();
  query?.addEventListener("change", notify);
  return () => query?.removeEventListener("change", notify);
}

/**
 * One device-wide mode; route changes never override it. In Automatic the
 * sidebar folds below the width breakpoint, and the toggle folds or unfolds it
 * only until the window next crosses that breakpoint, so Automatic keeps
 * working. In Expanded or Icons the toggle switches between the two and saves.
 */
export default function useNavRailCollapse() {
  const mode = useNavRailMode();
  const fold = useSessionFold();
  const narrow = useSyncExternalStore(
    subscribeNarrow,
    () => narrowQuery()?.matches ?? false,
  );
  const collapsed = mode === "auto" ? (fold ?? narrow) : mode === "collapsed";
  const lastNarrow = useRef(narrow);
  useEffect(() => {
    if (lastNarrow.current === narrow) return;
    lastNarrow.current = narrow;
    setSessionFold(null);
  }, [narrow]);
  // The title bar button stays mounted. Let WebKit retain keyboard focus
  // without forcing a focus ring and tooltip on pointer clicks.
  const toggle = useCallback(() => {
    if (mode === "auto") {
      setSessionFold(!collapsed);
      return;
    }
    try {
      saveNavRailMode(collapsed ? "expanded" : "collapsed");
    } catch {
      notify(
        "Couldn’t save the sidebar preference. It will reset when Pipeline restarts.",
        "error",
      );
    }
  }, [collapsed, mode]);

  const toggleFromMenu = useEffectEvent(toggle);

  useEffect(() => {
    if (!isMac) return;
    const off = listenNative("menu:toggle-sidebar", () =>
      toggleFromMenu(),
    ).catch(() => undefined);
    return () => {
      void off.then((unlisten) => unlisten?.());
    };
  }, []);

  useEffect(() => {
    if (!isMac) return;
    appClient.setSidebarMenuCollapsed(collapsed).catch(() => undefined);
  }, [collapsed]);

  return { collapsed, toggle };
}
