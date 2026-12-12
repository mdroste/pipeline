import {
  workspaceDestinations,
  type WorkspaceDestination,
} from "../../lib/workspaceNavigation";
import type { IconName } from "../../ui/icons";
import type { WorkspaceRailReport } from "./navRailSlot";
import { NavIcon } from "./NavRows";

const shortcuts: {
  destination: WorkspaceDestination;
  label: string;
  icon: IconName;
}[] = [
  { destination: "files", label: "Files", icon: "folder" },
  { destination: "documents", label: "Documents", icon: "book" },
  { destination: "edits", label: "Changes", icon: "check" },
  { destination: "reviews", label: "Project reviews", icon: "review" },
  { destination: "memory", label: "Notes", icon: "notes" },
  { destination: "conversations", label: "Conversations", icon: "assistant" },
];

/** Direct project actions leave the file tree as the only working sidebar. */
export default function ProjectShortcuts({
  workspace,
}: {
  workspace: WorkspaceRailReport;
}) {
  return (
    <div
      role="group"
      aria-label="Project tools"
      className="nav-project-shortcuts"
    >
      {shortcuts.map(({ destination, label, icon }) => (
        <NavIcon
          key={destination}
          icon={icon}
          label={
            destination === "reviews" && workspace.projectName
              ? `${workspace.projectName} reviews`
              : label
          }
          tooltip={`${label} · ${workspace.projectName}`}
          disabled={workspace.disabled}
          current={
            !!workspace.destination &&
            workspaceDestinations[workspace.destination].section ===
              workspaceDestinations[destination].section
          }
          onClick={() => workspace.openView(destination)}
        />
      ))}
    </div>
  );
}
