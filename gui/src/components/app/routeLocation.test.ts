import { describe, expect, it } from "vitest";
import { loadingLabel } from "./RouteBoundary";
import { navigationKey, routeLocation, windowTitle } from "./routeLocation";

describe("routeLocation", () => {
  it("names pages the way the sidebar does", () => {
    expect(routeLocation({ page: "history" })).toEqual({
      trail: ["Reviews", "Review history"],
      title: "Review history",
    });
    expect(routeLocation({ page: "activity" }).trail).toEqual(["All activity"]);
    expect(routeLocation({ page: "projects" }).trail).toEqual([
      "Reviews",
      "Review history",
      "Collections",
    ]);
    expect(routeLocation({ page: "tasks" }).trail).toEqual([
      "Automations",
      "All automations",
    ]);
    expect(routeLocation({ page: "tasks", view: "scheduled" }).trail).toEqual([
      "Automations",
      "Schedules",
    ]);
    expect(routeLocation({ page: "project-index" }).trail).toEqual([
      "Projects",
      "All projects",
    ]);
    expect(
      routeLocation({ page: "project-index", conversations: "unfiled" }).title,
    ).toBe("Unfiled conversations");
  });

  it("puts the project and its section in the trail and the window title", () => {
    const location = routeLocation(
      { page: "workspace", projectId: "p" },
      { projectName: "Thesis draft", inProject: true, destination: "exhibits" },
    );
    expect(location.trail).toEqual(["Thesis draft", "Documents"]);
    expect(windowTitle(location)).toBe("Thesis draft · Documents — Pipeline");
    expect(
      routeLocation({ page: "workspace" }, { inProject: false }).title,
    ).toBe("Conversation");
  });

  it("names an open review by its document", () => {
    expect(
      routeLocation({ page: "main", runKey: "k" }, { runLabel: "draft.pdf" })
        .trail,
    ).toEqual(["Reviews", "draft.pdf"]);
    expect(routeLocation({ page: "main" }).title).toBe("New review");
    // A saved report names the window too, as its header does.
    const report = routeLocation(
      { page: "history", runId: "r" },
      { reportTitle: "Minimum wage draft v7" },
    );
    expect(report.trail).toEqual(["Reviews", "Minimum wage draft v7"]);
    expect(windowTitle(report)).toBe("Minimum wage draft v7 — Pipeline");
  });

  it("changes the navigation key for pages and sections, not in-page updates", () => {
    expect(navigationKey({ page: "history", runId: "a" })).toBe(
      navigationKey({ page: "history", runId: "b" }),
    );
    expect(
      navigationKey({ page: "workspace" }, { destination: "files" }),
    ).not.toBe(navigationKey({ page: "workspace" }, { destination: "memory" }));
    // Two views of one section are one place.
    expect(
      navigationKey({ page: "workspace" }, { destination: "documents" }),
    ).toBe(navigationKey({ page: "workspace" }, { destination: "writing" }));
  });

  it("labels the loading spinner with the page", () => {
    expect(loadingLabel({ page: "history" })).toBe("Loading Review history…");
    expect(loadingLabel({ page: "workspace" })).toBe("Loading project…");
  });
});
