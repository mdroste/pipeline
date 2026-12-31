// Where the window is, in the sidebar's words: the title strip shows the trail,
// and the window title and screen-reader announcements use the page's name.
// Labels match the sidebar rows and the page headers, so one place is never
// called two things.

import type { AppRoute } from "../../lib/router";
import {
  workspaceDestinations,
  workspaceSections,
  type WorkspaceDestination,
} from "../../lib/workspaceNavigation";

export interface RouteLocation {
  /** From the outermost place to the page, as the title strip shows them. */
  trail: string[];
  /** The page's own name, for the window title and announcements. */
  title: string;
}

export interface LocationContext {
  /** The open project, as the Workspace page reports it. */
  projectName?: string | null;
  /** Whether the Workspace page has a project open (false: unfiled). */
  inProject?: boolean;
  /** The project view on screen, as the Workspace page reports it. */
  destination?: WorkspaceDestination;
  /** The review on screen when a run is open. */
  runLabel?: string | null;
  /** The saved report open in Review history. */
  reportTitle?: string | null;
}

const place = (title: string, ...outer: string[]): RouteLocation => ({
  trail: [...outer, title],
  title,
});

function sectionLabel(destination: WorkspaceDestination | undefined) {
  const section = workspaceDestinations[destination ?? "overview"]?.section;
  return (
    workspaceSections.find((entry) => entry.id === section)?.label ?? "Overview"
  );
}

export function routeLocation(
  route: AppRoute,
  context: LocationContext = {},
): RouteLocation {
  switch (route.page) {
    case "home":
      return place("Home");
    case "dashboard":
      return place("Dashboard");
    case "activity":
      return place("All activity");
    case "project-index":
      return route.conversations === "unfiled"
        ? place("Unfiled conversations", "Projects")
        : route.conversations
          ? place("Conversations", "Projects")
          : place("All projects", "Projects");
    case "workspace": {
      if (context.inProject === false) return place("Conversation");
      const destination =
        context.destination ??
        (route.destination as WorkspaceDestination | undefined) ??
        (route.sessionId && route.surface === "chat"
          ? "conversations"
          : undefined);
      const section = sectionLabel(destination);
      const project = context.projectName;
      return project
        ? { trail: [project, section], title: `${project} · ${section}` }
        : place(section, "Project");
    }
    case "tasks":
      return place(
        route.create
          ? "New automation"
          : route.view === "scheduled"
            ? "Schedules"
            : "All automations",
        "Automations",
      );
    case "main":
      return route.runKey
        ? place(context.runLabel || "Review", "Reviews")
        : place("New review", "Reviews");
    case "history":
      return place(context.reportTitle || "Review history", "Reviews");
    case "batch":
      return place("Batch reviews", "Reviews");
    case "projects":
      return {
        trail: ["Reviews", "Review history", "Collections"],
        title: "Review collections",
      };
    case "pipeline":
      return {
        trail: ["Reviews", "Workflow designer"],
        title: "Workflow designer",
      };
    case "gallery":
      return {
        trail: ["Reviews", "Workflow designer", "Gallery"],
        title: "Workflow gallery",
      };
    case "settings":
      return place("Settings");
    case "help":
      return place("Help");
  }
}

/** The window title for a location: "Review history — Pipeline". */
export const windowTitle = (location: RouteLocation) =>
  `${location.title} — Pipeline`;

/**
 * Changes when the researcher moves to another page, project, or project
 * section, but not for updates inside a page, such as selecting a run in
 * Review history. Focus moves only when this changes.
 */
export function navigationKey(route: AppRoute, context: LocationContext = {}) {
  switch (route.page) {
    case "workspace":
      return [
        route.page,
        route.projectId ?? "",
        context.inProject === false ? "unfiled" : "",
        sectionLabel(
          context.destination ??
            (route.destination as WorkspaceDestination | undefined),
        ),
      ].join("|");
    case "main":
      return `${route.page}|${route.runKey ?? ""}`;
    default:
      return route.page;
  }
}
