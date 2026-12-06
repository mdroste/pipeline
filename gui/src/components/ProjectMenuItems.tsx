// The one action list for a project. The Projects page rows, the desk title
// and the sidebar's project rows show these items, in this order, in their
// menus and on right-click. Each place passes the actions it can carry out,
// and the rest stay hidden.
import { copyText } from "../lib/clipboard";
import { loadProjectPins, saveProjectPins } from "../lib/projectIndex";
import { router } from "../lib/router";
import {
  workspaceSections,
  type WorkspaceDestination,
} from "../lib/workspaceNavigation";
import { MenuGroups, MenuItem, MenuLabel } from "../ui";
import { notify } from "./DialogService";

export interface ProjectMenuActions {
  open?: () => void;
  /** Opens one of the project's sections, listed under "Go to". */
  goTo?: (destination: WorkspaceDestination) => void;
  newConversation?: () => void;
  /** The project folder, for Copy folder path. */
  root?: string | null;
  /** Pins the project at the top of the Projects page. */
  pin?: { pinned: boolean; toggle: () => void };
  settings?: () => void;
}

/**
 * Go to, Pin and Project settings for a project, through the router and the
 * saved pins. For places other than the Projects page, which keeps its pins
 * in state. Call it when the menu renders, so Pin reads the current pins.
 */
export function projectRouteActions(
  projectId: string,
): Required<Pick<ProjectMenuActions, "goTo" | "pin" | "settings">> {
  const goTo = (destination: WorkspaceDestination) =>
    void router.navigate({
      page: "workspace",
      projectId,
      surface: "project",
      destination,
    });
  const pins = loadProjectPins();
  const pinned = pins.includes(projectId);
  return {
    goTo,
    pin: {
      pinned,
      toggle: () => {
        try {
          saveProjectPins(
            pinned
              ? pins.filter((pin) => pin !== projectId)
              : [...pins, projectId],
          );
        } catch {
          notify("The project pin could not be saved. Please try again.");
        }
      },
    },
    settings: () => goTo("project-settings"),
  };
}

export default function ProjectMenuItems({
  actions,
}: {
  actions: ProjectMenuActions;
}) {
  const { open, goTo, newConversation, root, pin, settings } = actions;
  return (
    <MenuGroups
      groups={[
        [
          open && <MenuItem onSelect={open}>Open</MenuItem>,
          goTo && <MenuLabel>Go to</MenuLabel>,
          ...(goTo
            ? workspaceSections.map((section) => (
                <MenuItem
                  key={section.id}
                  onSelect={() => goTo(section.destination)}
                >
                  {section.label}
                </MenuItem>
              ))
            : []),
        ],
        [
          newConversation && (
            <MenuItem onSelect={newConversation}>
              New conversation in this project
            </MenuItem>
          ),
        ],
        [
          root && (
            <MenuItem onSelect={() => void copyText(root, "folder path")}>
              Copy folder path
            </MenuItem>
          ),
        ],
        [
          pin && (
            <MenuItem onSelect={pin.toggle}>
              {pin.pinned ? "Unpin" : "Pin"}
            </MenuItem>
          ),
          settings && <MenuItem onSelect={settings}>Project settings</MenuItem>,
        ],
      ]}
    />
  );
}
