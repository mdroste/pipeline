// The tabs under a project section. Every view in a section is a tab, in a
// fixed order, so nothing hides behind a menu.
import {
  sectionTabs,
  workspaceDestinations,
  type WorkspaceDestination,
} from "../../lib/workspaceNavigation";

export default function ProjectSubnav({
  tab,
  onSelect,
}: {
  tab: WorkspaceDestination;
  onSelect: (tab: WorkspaceDestination) => void;
}) {
  return (
    <nav
      aria-label={`${workspaceDestinations[tab].section} destinations`}
      className="flex shrink-0 items-center gap-0.5 overflow-x-auto border-b border-line py-1 pl-[calc(var(--ui-page-gutter)-0.625rem)] pr-[var(--ui-page-gutter)]"
    >
      {sectionTabs(tab).map((id) => (
        <button
          key={id}
          type="button"
          aria-current={id === tab ? "page" : undefined}
          onClick={() => onSelect(id)}
          className="ui-tab"
        >
          {workspaceDestinations[id].label}
        </button>
      ))}
    </nav>
  );
}
