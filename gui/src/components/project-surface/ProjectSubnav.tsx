// The tabs of a project section. Every view in a section is a tab, in a
// fixed order, so nothing hides behind a menu. Inside a desk the tabs sit in
// its top bar, beside the project's name; elsewhere they are a row of their own.
import { createPortal } from "react-dom";
import {
  sectionTabs,
  tabLabel,
  workspaceDestinations,
  type WorkspaceDestination,
} from "../../lib/workspaceNavigation";
import { useDeskToolbar } from "../deskToolbar";

export default function ProjectSubnav({
  tab,
  onSelect,
}: {
  tab: WorkspaceDestination;
  onSelect: (tab: WorkspaceDestination) => void;
}) {
  const desk = useDeskToolbar();
  const nav = (
    <nav
      aria-label={`${workspaceDestinations[tab].section} destinations`}
      className={
        desk?.slot
          ? undefined
          : "flex shrink-0 items-center gap-0.5 overflow-x-auto border-b border-line py-1 pl-[calc(var(--ui-page-gutter)-0.625rem)] pr-[var(--ui-page-gutter)]"
      }
    >
      {sectionTabs(tab).map((id) => (
        <button
          key={id}
          type="button"
          aria-current={id === tab ? "page" : undefined}
          disabled={desk?.disabled}
          onClick={() => onSelect(id)}
          className="ui-tab"
        >
          {tabLabel(id)}
        </button>
      ))}
    </nav>
  );
  return desk?.slot ? createPortal(nav, desk.slot) : nav;
}
