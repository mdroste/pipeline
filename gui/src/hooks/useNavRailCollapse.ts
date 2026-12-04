import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useSyncExternalStore,
} from "react";
import { listen } from "@tauri-apps/api/event";
import { appClient } from "../lib/appClient";
import { isMac } from "../lib/platform";

import { saveNavRailMode, useNavRailMode } from "../lib/navRailPreferences";
import { notify } from "../components/DialogService";

/** Automatic mode follows available window width on every route. */
export const NAV_RAIL_NARROW_QUERY = "(max-width: 1179px)";

const narrowQuery = () =>
  typeof window.matchMedia === "function"
    ? window.matchMedia(NAV_RAIL_NARROW_QUERY)
    : null;

function subscribeNarrow(notify: () => void) {
  const query = narrowQuery();
  query?.addEventListener("change", notify);
  return () => query?.removeEventListener("change", notify);
}

/** One device-wide preference; route changes never override an explicit choice. */
export default function useNavRailCollapse() {
  const mode = useNavRailMode();
  const narrow = useSyncExternalStore(
    subscribeNarrow,
    () => narrowQuery()?.matches ?? false,
  );
  const collapsed = mode === "auto" ? narrow : mode === "collapsed";
  const toggleRef = useRef<HTMLButtonElement>(null);
  const toggled = useRef(false);

  useLayoutEffect(() => {
    if (!toggled.current) return;
    toggled.current = false;
    toggleRef.current?.focus({ preventScroll: true });
  }, [collapsed]);

  const flip = useCallback(() => {
    try {
      saveNavRailMode(collapsed ? "expanded" : "collapsed");
    } catch {
      notify(
        "Could not save the sidebar preference. It will reset when Pipeline restarts.",
      );
    }
  }, [collapsed]);

  const toggle = useCallback(() => {
    toggled.current = true;
    flip();
  }, [flip]);

  const flipFromMenu = useRef(flip);
  useLayoutEffect(() => {
    flipFromMenu.current = () => {
      toggled.current = document.activeElement === toggleRef.current;
      flip();
    };
  }, [flip]);

  useEffect(() => {
    if (!isMac) return;
    const off = listen("menu:toggle-sidebar", () =>
      flipFromMenu.current(),
    ).catch(() => undefined);
    return () => {
      void off.then((unlisten) => unlisten?.());
    };
  }, []);

  useEffect(() => {
    if (!isMac) return;
    appClient.setSidebarMenuCollapsed(collapsed).catch(() => undefined);
  }, [collapsed]);

  return { collapsed, toggle, toggleRef };
}
