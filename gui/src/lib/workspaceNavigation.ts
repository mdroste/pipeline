/** Presentation routes only. None of these preferences grants assistant access. */
export const workspaceDestinations = {
  overview: { label: "Project overview", section: "overview" },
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
  edits: { label: "Review edits", section: "changes" },
  "version-control": { label: "Version control", section: "changes" },
  memory: { label: "Notes", section: "notes" },
  tasks: { label: "Action items", section: "notes" },
  conversations: { label: "Conversations", section: "conversations" },
} as const;
export type WorkspaceDestination = keyof typeof workspaceDestinations;

/** Every view a researcher can open, in section order. */
export const openDestinations = Object.keys(
  workspaceDestinations,
) as WorkspaceDestination[];

export const workspaceSections = [
  {
    id: "overview",
    label: "Overview",
    description: "Project activity and what to do next",
    destination: "overview",
    icon: "project",
  },
  {
    id: "paper",
    label: "Documents",
    description: "Papers, slides, and their saved versions",
    destination: "documents",
    icon: "message",
  },
  {
    id: "files",
    label: "Files",
    description: "Everything in the project folder",
    destination: "files",
    icon: "attachment",
  },
  {
    id: "reviews",
    label: "Reviews",
    description: "Reviews, their findings, and replies to referees",
    destination: "reviews",
    icon: "research",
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
    icon: "outline",
  },
  {
    id: "conversations",
    label: "Conversations",
    description: "This project's conversations with the assistant",
    destination: "conversations",
    icon: "assistant",
  },
] as const;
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

/** A tab's name where it is shorter than the view's own. */
export const tabLabel = (destination: WorkspaceDestination) =>
  destination === "overview"
    ? "Overview"
    : workspaceDestinations[destination].label;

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
