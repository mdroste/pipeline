// What app search offers besides saved work: the pages it can open, the type
// chips that narrow results, and the icon each kind of result shows. Page
// names match the sidebar and the page headers.

import { router, type AppRoute } from "../../lib/router";
import type { IconName } from "../../ui/icons";

/** One search result, whatever kind of thing it opens. */
export interface SearchEntry {
  id: string;
  label: string;
  hint: string;
  /** In a single-kind group the heading already identifies the type. */
  context?: string;
  group: string;
  current?: boolean;
  updated?: number;
  text?: string;
  /** Show an excerpt of `text` around the query, computed for shown rows. */
  excerpt?: boolean;
  matchedQuery?: string;
  /** Where a document, note, file or finding opens. */
  contentRoute?: AppRoute;
  /** Keeps results in the order their search returned them. */
  order?: number;
  projectId?: string | null;
  /** The result's own type when it is listed under Recent. */
  kind?: string;
  run: () => void;
}

/** An entry with what filtering and ranking read, lowercased once. */
export interface IndexedEntry {
  entry: SearchEntry;
  label: string;
  haystack: string;
}

export const goTo = (route: AppRoute) => () => void router.navigate(route);

/** The saved document version or file a content result opens. */
export const contentTarget = (route: AppRoute) =>
  route.page === "workspace"
    ? JSON.stringify([route.projectId, route.revisionId, route.file])
    : null;

export type SearchChip =
  | "all"
  | "projects"
  | "conversations"
  | "documents"
  | "reviews"
  | "automations"
  | "settings";

/** Each chip and the result groups it keeps; "All types" keeps every group. */
export const SEARCH_CHIPS: readonly {
  id: SearchChip;
  label: string;
  groups?: readonly string[];
}[] = [
  { id: "all", label: "All types" },
  { id: "projects", label: "Projects", groups: ["Projects", "Project views"] },
  {
    id: "conversations",
    label: "Conversations",
    groups: ["Conversations", "Messages"],
  },
  {
    id: "documents",
    label: "Documents",
    groups: ["Documents", "Notes", "Files"],
  },
  { id: "reviews", label: "Reviews", groups: ["Reviews", "Findings"] },
  { id: "automations", label: "Automations", groups: ["Automations"] },
  { id: "settings", label: "Settings", groups: ["Settings"] },
];

/** The chip for a type another surface asks for, such as "Conversations". */
export function chipForKind(kind: string | undefined): SearchChip {
  const match = SEARCH_CHIPS.find(
    (chip) =>
      chip.label === kind ||
      (kind !== undefined && chip.groups?.includes(kind)),
  );
  return match?.id ?? "all";
}

/** The type the document and file contents search reads for a chip. */
export const contentKind = (chip: SearchChip) =>
  chip === "all" || chip === "documents" ? "All types" : "None";

/** The type the conversation message search reads for a chip. */
export const messageKind = (chip: SearchChip) =>
  chip === "all" ? "All types" : chip === "conversations" ? "Messages" : "None";

/** Groups that may appear under Recent while nothing is typed. */
export const RECENT_GROUPS: readonly string[] = [
  "Projects",
  "Conversations",
  "Reviews",
  "Automations",
];

export const GROUP_ICON: Record<string, IconName> = {
  Projects: "project",
  "Project views": "folder",
  Conversations: "assistant",
  Messages: "assistant",
  Documents: "manuscript",
  Notes: "notes",
  Files: "file",
  Findings: "review",
  Reviews: "review",
  Automations: "tasks",
  Settings: "settings",
  Pages: "arrow",
};

/** Pages search opens directly, with extra words they answer to. */
export const SEARCH_PAGES: readonly (readonly [string, AppRoute, string?])[] = [
  ["Home", { page: "home" }],
  ["Dashboard", { page: "dashboard" }],
  ["All activity", { page: "activity" }, "running queued live all activity"],
  ["Projects", { page: "project-index" }, "all projects chats conversations"],
  ["New review", { page: "main" }, "start review"],
  ["Review history", { page: "history" }, "past reviews"],
  ["Batch reviews", { page: "batch" }, "batch several documents progress"],
  ["Review collections", { page: "projects" }, "collections"],
  [
    "Workflow designer",
    { page: "pipeline" },
    "review designs designer profile",
  ],
  ["Workflow gallery", { page: "gallery" }, "templates review design gallery"],
  ["All automations", { page: "tasks" }, "automations active history"],
  [
    "Schedules",
    { page: "tasks", view: "scheduled" },
    "scheduled recurring repeating automations",
  ],
  ["Settings", { page: "settings" }, "preferences"],
  ["Help", { page: "help" }, "shortcuts keyboard guide"],
];
