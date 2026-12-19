import {
  workspaceDestinations,
  workspaceSections,
} from "../../lib/workspaceNavigation";
import type { WorkspaceRailReport } from "./navRailSlot";
import { NavIcon } from "./NavRows";

/**
 * The open project's sections in the collapsed rail. They come from the one
 * section registry, so the rail shows the same sections, in the same order,
 * with the same names and icons as the expanded sidebar.
 */
export default function ProjectShortcuts({
  workspace,
}: {
  workspace: WorkspaceRailReport;
}) {
  return (
    <div
      role="group"
      aria-label="Project sections"
      className="nav-project-shortcuts"
    >
      {workspaceSections.map((section) => (
        <NavIcon
          key={section.id}
          icon={section.icon}
          label={section.label}
          tooltip={`${section.label} · ${workspace.projectName}`}
          disabled={workspace.disabled}
          current={
            !!workspace.destination &&
            workspaceDestinations[workspace.destination].section === section.id
          }
          onClick={() => workspace.openView(section.destination)}
        />
      ))}
    </div>
  );
}
