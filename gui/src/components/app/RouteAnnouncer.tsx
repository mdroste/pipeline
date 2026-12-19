// Tells the window and assistive technology where the researcher has gone.
// The document and window titles follow every location. When the move began
// outside the page (the sidebar, Search, a menu, Back), focus goes to the new
// page's h1 once it renders, so keyboard and screen-reader users land on it.
// A move that began inside the page, such as a tab or a text field, keeps its
// focus, and so do a dialog and a page that focuses something itself.
// Whenever focus does not reach a heading, a polite live region names the
// page instead.

import { useEffect, useRef, useState, type RefObject } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { dialogOpen } from "./historyNavigation";
import { windowTitle, type RouteLocation } from "./routeLocation";

/** How long a lazy page has to draw its heading before the move is announced. */
const HEADING_WAIT_MS = 1500;

function showTitle(title: string) {
  document.title = title;
  try {
    void getCurrentWindow()
      .setTitle(title)
      .catch(() => undefined);
  } catch {
    /* Outside the desktop app the document title is enough. */
  }
}

export default function RouteAnnouncer({
  location,
  navigationKey,
  contentRef,
}: {
  location: RouteLocation;
  navigationKey: string;
  /** The page's scroller; its h1 receives focus. */
  contentRef: RefObject<HTMLElement | null>;
}) {
  const title = windowTitle(location);
  useEffect(() => showTitle(title), [title]);

  const [announcement, setAnnouncement] = useState("");
  const pageTitle = useRef(location.title);
  pageTitle.current = location.title;
  const firstKey = useRef(navigationKey);
  useEffect(() => {
    // The page a launch opens on is where focus already starts.
    if (firstKey.current === navigationKey) return;
    firstKey.current = "";
    const content = contentRef.current;
    if (!content) return;
    const origin = document.activeElement;
    const announce = () => setAnnouncement(pageTitle.current);
    const fromOutside =
      !origin || origin === document.body || !content.contains(origin);
    // A dialog, such as a walkthrough card, keeps the focus it holds.
    const inDialog = !!origin?.closest('[role="dialog"], [role="alertdialog"]');
    if (!fromOutside || inDialog || dialogOpen()) {
      announce();
      return;
    }
    let done = false;
    const attempt = () => {
      if (done) return true;
      const active = document.activeElement;
      // The page or the researcher has put focus somewhere on purpose.
      if (active && active !== origin && active !== document.body) {
        announce();
        return (done = true);
      }
      if (dialogOpen()) {
        announce();
        return (done = true);
      }
      const heading = content.querySelector<HTMLElement>("h1");
      if (!heading) return false;
      if (!heading.hasAttribute("tabindex"))
        heading.setAttribute("tabindex", "-1");
      heading.focus({ preventScroll: true });
      setAnnouncement("");
      return (done = true);
    };
    if (attempt()) return;
    const observer = new MutationObserver(() => {
      if (attempt()) observer.disconnect();
    });
    observer.observe(content, { childList: true, subtree: true });
    const timer = window.setTimeout(() => {
      observer.disconnect();
      if (!done) {
        done = true;
        announce();
      }
    }, HEADING_WAIT_MS);
    return () => {
      done = true;
      observer.disconnect();
      window.clearTimeout(timer);
    };
  }, [navigationKey, contentRef]);

  return (
    <p className="sr-only" aria-live="polite" data-testid="route-announcer">
      {announcement}
    </p>
  );
}
