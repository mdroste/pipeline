import { useLayoutEffect, useRef, type ReactNode } from "react";
// The project header's one job: the open section's name, then that section's
// own views as tabs, in a fixed order, so nothing hides behind a menu. The
// sidebar chooses the section; these tabs only choose a view inside it. Inside
// a desk this sits in its top bar, after the project switcher; elsewhere the
// tabs are a row of their own.
import { createPortal } from "react-dom";
import {
  sectionLabel,
  sectionTabs,
  tabLabel,
  type WorkspaceDestination,
} from "../../lib/workspaceNavigation";
import { useDeskToolbar } from "../deskToolbar";

/** A tab that is not one destination of its own, as in Changes. */
export interface SubnavView {
  id: string;
  label: ReactNode;
  current: boolean;
  onSelect: () => void;
}

export default function ProjectSubnav({
  tab,
  onSelect,
  views,
}: {
  /** The open view; it names the section. */
  tab: WorkspaceDestination;
  onSelect: (tab: WorkspaceDestination) => void;
  /** The section's views when they are not its destinations. Empty for a
   * section that shows only its name. */
  views?: SubnavView[];
}) {
  const desk = useDeskToolbar();
  const strip = useRef<HTMLElement>(null);
  const tabs: SubnavView[] =
    views ??
    sectionTabs(tab).map((id) => ({
      id,
      label: tabLabel(id),
      current: id === tab,
      onSelect: () => onSelect(id),
    }));
  const current = tabs.find((view) => view.current)?.id;
  useLayoutEffect(() => {
    const nav = strip.current;
    const active = nav?.querySelector<HTMLElement>('[aria-current="page"]');
    if (!nav || !active) return;
    const reveal = () => {
      const bounds = nav.getBoundingClientRect();
      const item = active.getBoundingClientRect();
      if (item.left < bounds.left) nav.scrollLeft += item.left - bounds.left;
      else if (item.right > bounds.right)
        nav.scrollLeft += item.right - bounds.right;
    };
    reveal();
    if (typeof ResizeObserver === "undefined") return;
    const resize = new ResizeObserver(reveal);
    resize.observe(nav);
    resize.observe(active);
    return () => resize.disconnect();
  }, [current, desk?.slot]);
  const section = sectionLabel(tab);
  // A section with one view has nothing to choose between.
  const nav = tabs.length > 1 && (
    <nav
      ref={strip}
      aria-label={`${section} views`}
      className={
        desk?.slot
          ? undefined
          : "flex shrink-0 items-center gap-0.5 overflow-x-auto border-b border-line py-1 pl-[calc(var(--ui-page-gutter)-0.625rem)] pr-[var(--ui-page-gutter)]"
      }
    >
      {tabs.map((view) => (
        <button
          key={view.id}
          type="button"
          aria-current={view.current ? "page" : undefined}
          disabled={desk?.disabled}
          onClick={view.onSelect}
          className="ui-tab"
        >
          {view.label}
        </button>
      ))}
    </nav>
  );
  if (!desk?.slot) return nav || null;
  return createPortal(
    <>
      <span className="workspace-desk-section">{section}</span>
      {nav}
    </>,
    desk.slot,
  );
}
