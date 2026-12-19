/** The open project's sections in the expanded sidebar, from the one section
 * registry, so they match the collapsed rail's order and names. */
import {
  workspaceDestinations,
  workspaceSections,
  type WorkspaceDestination,
} from "../lib/workspaceNavigation";
import Tooltip from "../ui/Tooltip";

export default function WorkspaceProjectNavigation({
  sections = workspaceSections,
  destination,
  disabled,
  onNavigate,
}: {
  /** The sidebar lists conversations separately, below these rows. */
  sections?: readonly (typeof workspaceSections)[number][];
  /** null when no section is the current place, as when a conversation fills
   *  the page. */
  destination: WorkspaceDestination | null;
  disabled: boolean;
  onNavigate: (destination: WorkspaceDestination) => void;
}) {
  return (
    <nav aria-label="Project sections" className="nav-slot">
      {sections.map((section) => (
        <Tooltip key={section.id} label={section.description} side="right">
          <button
            type="button"
            className="nav-child"
            disabled={disabled}
            aria-current={
              destination &&
              workspaceDestinations[destination].section === section.id
                ? "page"
                : undefined
            }
            onClick={() => onNavigate(section.destination)}
          >
            <span className="nav-row-label">{section.label}</span>
          </button>
        </Tooltip>
      ))}
    </nav>
  );
}
