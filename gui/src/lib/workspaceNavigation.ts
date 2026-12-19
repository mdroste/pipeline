import type { IconName } from "../ui/icons";

/**
 * Presentation routes only. None of these preferences grants assistant access.
 * Each label is the one name of its view: the section tabs, search, the
 * right-click Go to menu and links to the view all use it. The one exception
 * is a tab whose header already names its group: Summary under Overview, and
 * General, Commands and Sharing under Project settings (see tabLabel).
 */
export const workspaceDestinations = {
  overview: { label: "Overview", section: "overview" },
  checks: { label: "Checks", section: "overview" },
  journal: { label: "Journal", section: "overview" },
  "project-settings": { label: "Project settings", section: "overview" },
  execution: { label: "Command settings", section: "overview" },
  exchange: { label: "Share project", section: "overview" },
  documents: { label: "Documents", section: "paper" },
  writing: { label: "Editor", section: "paper" },
  exhibits: { label: "Tables & figures", section: "paper" },
  files: { label: "Files", section: "files" },
  reviews: { label: "Reviews & findings", section: "reviews" },
  responses: { label: "Responses", section: "reviews" },
  review: { label: "Send for review", section: "reviews" },
  edits: { label: "Assistant edits", section: "changes" },
  "version-control": { label: "Your changes", section: "changes" },
  memory: { label: "Notes", section: "notes" },
  tasks: { label: "Action items", section: "notes" },
  conversations: { label: "Conversations", section: "conversations" },
} as const;
export type WorkspaceDestination = keyof typeof workspaceDestinations;

/** Every view a researcher can open, in section order. */
export const openDestinations = Object.keys(
  workspaceDestinations,
) as WorkspaceDestination[];

/**
 * The project's sections, in the one order every navigation uses: the
 * expanded sidebar, the collapsed icon rail, search, menus and help all read
 * their names, order and icons from here. Conversations come last; the
 * sidebar lists them in their own group below the other sections.
 */
export const workspaceSections = [
  {
    id: "overview",
    label: "Overview",
    description: "Project activity and what to do next",
    destination: "overview",
    icon: "columns",
  },
  {
    id: "paper",
    label: "Documents",
    description: "Papers, slides, and their saved versions",
    destination: "documents",
    icon: "book",
  },
  {
    id: "files",
    label: "Files",
    description: "Everything in the project folder",
    destination: "files",
    icon: "folder",
  },
  {
    id: "reviews",
    label: "Reviews",
    description: "Reviews, their findings, and replies to referees",
    destination: "reviews",
    icon: "review",
  },
  {
    id: "changes",
    label: "Changes",
    description: "Edits the assistant proposed, and version control",
    destination: "edits",
    icon: "check",
  },
  {
    id: "notes",
    label: "Notes",
    description: "Notes the assistant can use, and action items",
    destination: "memory",
    icon: "notes",
  },
  {
    id: "conversations",
    label: "Conversations",
    description: "This project's conversations with the assistant",
    destination: "conversations",
    icon: "assistant",
  },
] as const satisfies readonly {
  id: string;
  label: string;
  description: string;
  destination: WorkspaceDestination;
  icon: IconName;
}[];
/**
 * A saved or linked value that names a view the project still offers. Views
 * retired in the projects overhaul (Theory, Experiments, Claims and the rest)
 * fail this check, so a layout, pin or link that names one opens the overview.
 */
export const isWorkspaceDestination = (
  value: unknown,
): value is WorkspaceDestination =>
  typeof value === "string" &&
  Object.prototype.hasOwnProperty.call(workspaceDestinations, value);
export const destinationsInSection = (destination: WorkspaceDestination) =>
  openDestinations.filter(
    (id) =>
      workspaceDestinations[id].section ===
      workspaceDestinations[destination].section,
  );

/** One line on what a view is for, shown at the top of its page. Views that
 * fill the pane with their own work, such as Files, have none. */
export const destinationHints: Partial<Record<WorkspaceDestination, string>> = {
  "project-settings":
    "The project's assistants, documents, folder, and version control.",
  execution: "The local commands Pipeline may run for this project.",
  reviews: "Reviews of this project's documents and their findings.",
  responses: "Replies to referees and editors, comment by comment.",
  edits: "Proposed changes to accept or decline.",
  review: "Send a chosen version out for review.",
  exchange: "Package this project to share with someone else.",
  tasks: "What still needs doing in this project.",
  memory: "Notes the assistant can use in this project.",
  conversations: "This project's conversations with the assistant.",
  journal:
    "What happened in this project, day by day, read from Git and Pipeline's records.",
};

/**
 * Project settings is one page whose parts are tabs: General (the project's
 * assistants, documents, folder, version control, and milestones), Commands
 * and Sharing. Search and menus keep each view's full name.
 */
const settingsTabs: Partial<Record<WorkspaceDestination, string>> = {
  "project-settings": "General",
  execution: "Commands",
  exchange: "Sharing",
};

/** A tab's name. The overview's own tab sits under the Overview section's
 * name, so it is called Summary there instead of repeating it. */
export const tabLabel = (destination: WorkspaceDestination) =>
  destination === "overview"
    ? "Summary"
    : (settingsTabs[destination] ?? workspaceDestinations[destination].label);

/** The name the project header shows for a view: its section as the sidebar
 * names it, or Project settings for the settings tabs. */
export const sectionLabel = (destination: WorkspaceDestination) =>
  settingsTabs[destination]
    ? "Project settings"
    : (workspaceSections.find(
        (section) => section.id === workspaceDestinations[destination].section,
      )?.label ?? workspaceDestinations[destination].label);

/**
 * The tabs under a project section, always in the same order. The overview
 * sits beside its checks and its journal. Project setup pages appear only once
 * one of them is open, and then without the overview's own tabs.
 */
const overviewTabs: WorkspaceDestination[] = ["overview", "checks", "journal"];
export function sectionTabs(
  destination: WorkspaceDestination,
): WorkspaceDestination[] {
  if (overviewTabs.includes(destination)) return overviewTabs;
  return destinationsInSection(destination).filter(
    (id) => id === destination || !overviewTabs.includes(id),
  );
}

export const defaultWorkspacePins: WorkspaceDestination[] = [
  "files",
  "writing",
  "reviews",
];
export function loadWorkspacePins(workspaceId: string): WorkspaceDestination[] {
  try {
    const raw: unknown = JSON.parse(
      localStorage.getItem(`pipeline.workspace.pins.${workspaceId}`) ?? "null",
    );
    if (
      raw &&
      typeof raw === "object" &&
      "version" in raw &&
      raw.version === 1 &&
      "pins" in raw &&
      Array.isArray(raw.pins)
    )
      return [...new Set(raw.pins.filter(isWorkspaceDestination))].slice(0, 4);
  } catch {
    /* Corrupt or inaccessible optional preferences use defaults. */
  }
  return [...defaultWorkspacePins];
}
