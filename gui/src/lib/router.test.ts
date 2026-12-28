import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  parseRoute,
  restoreRoute,
  router,
  serializeRoute,
  type AppRoute,
} from "./router";

beforeEach(() => {
  localStorage.clear();
  router.init({ page: "home" });
  router.setGuard(null);
});

it("serializes and parses every destination round-trip", () => {
  const routes: AppRoute[] = [
    { page: "home" },
    { page: "dashboard" },
    { page: "tasks", investigationId: "study", view: "history" },
    { page: "main" },
    { page: "main", runKey: "run-1730000000000-3" },
    { page: "project-index" },
    { page: "project-index", conversations: "unfiled" },
    { page: "project-index", conversations: "all" },
    { page: "project-index", conversations: "archived" },
    { page: "workspace" },
    {
      page: "workspace",
      projectId: "ws one",
      surface: "project",
      destination: "files",
      folderId: "code folder",
    },
    {
      page: "workspace",
      projectId: "ws one",
      surface: "project",
      destination: "reviews",
    },
    { page: "workspace", sessionId: "sess-1", surface: "chat" },
    { page: "workspace", projectId: "研究/α%?#" },
    {
      page: "workspace",
      projectId: "trade",
      destination: "documents",
      revisionId: "rev/α?",
    },
    {
      page: "workspace",
      projectId: "trade",
      destination: "memory",
      noteId: "note/β#",
    },
    {
      page: "workspace",
      projectId: "trade",
      destination: "edits",
      editId: "checkpoint/1",
    },
    { page: "tasks" },
    { page: "tasks", taskId: "t1", taskSessionId: "s1" },
    { page: "tasks", discoveryId: "d1" },
    { page: "tasks", view: "scheduled" },
    { page: "tasks", view: "history", projectId: "p1" },
    { page: "tasks", create: true },
    { page: "pipeline" },
    { page: "gallery" },
    { page: "batch" },
    { page: "batch", batchId: "batch/one" },
    { page: "projects" },
    { page: "projects", collectionId: "collection/α%?#" },
    { page: "history" },
    { page: "history", runId: "run-9" },
    {
      page: "history",
      runId: "run-9",
      findingId: "finding/α?",
      projectId: "trade",
    },
    { page: "settings" },
    { page: "settings", section: "workflow", targetId: "usage-limit-fallback" },
    { page: "settings", section: "偏好/α%?#" },
    { page: "help" },
    { page: "help", section: "privacy" },
    { page: "help", section: "reviews" },
  ];
  for (const route of routes) {
    expect(parseRoute(serializeRoute(route)), serializeRoute(route)).toEqual(
      route,
    );
  }
  expect(serializeRoute({ page: "main", runKey: "run-1" })).toBe(
    "#/reviews/run/run-1",
  );
  expect(parseRoute("#/reviews/run")).toEqual({ page: "main" });
  expect(parseRoute("#/nowhere")).toBeNull();
  expect(parseRoute("")).toBeNull();
  expect(parseRoute("#/help?section=bogus")).toEqual({ page: "help" });
  expect(
    serializeRoute({ page: "project-index", conversations: "unfiled" }),
  ).toBe("#/projects?conversations=unfiled");
  expect(parseRoute("#/projects?conversations=bogus")).toEqual({
    page: "project-index",
  });
});

it.each([
  "#/project/%",
  "#/project/%2",
  "#/project/%GG",
  "#/settings/%E0%A4%A",
  "#/settings/%FF",
  "#/project/%ED%A0%80",
  "#/project/valid/%",
])("rejects malformed encoded segments in %s", (route) => {
  expect(parseRoute(route)).toBeNull();
});

it("falls back from a corrupted saved route to the legacy page or default", () => {
  localStorage.setItem("pipeline.ui.route", "#/project/%");
  localStorage.setItem("pipeline.ui.page", "home");
  expect(restoreRoute(localStorage)).toEqual({ page: "home" });
  localStorage.removeItem("pipeline.ui.page");
  expect(restoreRoute(localStorage)).toBeNull();
});

it("treats unreadable saved navigation as optional", () => {
  const storage = {
    getItem: vi.fn((key: string) => {
      if (key === "pipeline.ui.route")
        throw new DOMException("Blocked", "SecurityError");
      return "project-index";
    }),
  };
  expect(restoreRoute(storage)).toEqual({ page: "project-index" });
  storage.getItem.mockImplementation(() => {
    throw new DOMException("Blocked", "SecurityError");
  });
  expect(restoreRoute(storage)).toBeNull();
});

it("persists committed routes and restores them, ignoring junk", () => {
  router.apply({ page: "history", runId: "run-7" });
  expect(restoreRoute(localStorage)).toEqual({
    page: "history",
    runId: "run-7",
  });
  localStorage.setItem("pipeline.ui.route", "#/not/a/route");
  localStorage.setItem("pipeline.ui.page", "project-index");
  expect(restoreRoute(localStorage)).toEqual({ page: "project-index" });
  localStorage.removeItem("pipeline.ui.page");
  expect(restoreRoute(localStorage)).toBeNull();
});

it("opens a conversation at a message for one visit only", () => {
  const route: AppRoute = {
    page: "workspace",
    projectId: "trade",
    sessionId: "talk",
    surface: "chat",
    messageId: "item/α?#",
  };
  expect(parseRoute(serializeRoute(route))).toEqual(route);
  // A message belongs to a conversation; alone it names nothing.
  expect(
    parseRoute(serializeRoute({ page: "workspace", messageId: "item" })),
  ).toEqual({ page: "workspace" });
  expect(parseRoute("#/project?message=item")).toEqual({ page: "workspace" });
  // A relaunch reopens the conversation where it ends.
  router.apply(route);
  const { messageId: _message, ...conversation } = route;
  expect(restoreRoute(localStorage)).toEqual(conversation);
});

it("reopens a finished review's saved run after a restart", () => {
  router.apply({ page: "main", runKey: "run-1730000000000-3" });
  router.rememberForRestart({ page: "history", runId: "saved-run" });
  expect(router.route).toMatchObject({ page: "main" });
  expect(restoreRoute(localStorage)).toEqual({
    page: "history",
    runId: "saved-run",
  });
});

it("remembers a page's own moves without navigating", () => {
  router.apply({ page: "workspace", projectId: "first" });
  const heard = vi.fn();
  const stop = router.subscribe(heard);
  const { revision } = router.getSnapshot();
  router.remember({ page: "workspace", projectId: "second" });
  stop();
  expect(heard).not.toHaveBeenCalled();
  expect(router.getSnapshot().revision).toBe(revision);
  expect(router.route).toEqual({ page: "workspace", projectId: "first" });
  expect(restoreRoute(localStorage)).toEqual({
    page: "workspace",
    projectId: "second",
  });

  router.apply({ page: "tasks" });
  router.remember({ page: "workspace", projectId: "third" });
  expect(restoreRoute(localStorage)).toEqual({ page: "tasks" });
});

it("runs the guard on navigate and skips it on apply", async () => {
  const guard = vi.fn(async (next: AppRoute) => next.page !== "settings");
  router.setGuard(guard);
  expect(await router.navigate({ page: "settings" })).toBe(false);
  expect(router.route).toEqual({ page: "home" });
  expect(await router.navigate({ page: "tasks" })).toBe(true);
  expect(router.route).toEqual({ page: "tasks" });
  router.apply({ page: "settings" });
  expect(router.route).toEqual({ page: "settings" });
  expect(guard).toHaveBeenCalledTimes(2);
});

it("notifies subscribers with an increasing revision, even for equal routes", () => {
  const seen: number[] = [];
  const off = router.subscribe(({ revision }) => seen.push(revision));
  router.apply({ page: "tasks" });
  router.apply({ page: "tasks" });
  expect(seen.length).toBe(2);
  expect(seen[1]).toBeGreaterThan(seen[0]);
  off();
  router.apply({ page: "home" });
  expect(seen.length).toBe(2);
});

it("recovers from malformed initial and changed hashes and still follows valid navigation", async () => {
  window.history.replaceState(null, "", "#/settings/%E0%A4%A");
  router.installHashSync();
  expect(router.route).toEqual({ page: "home" });
  expect(window.location.hash).toBe("#/home");
  router.apply({ page: "history", runId: "r1" });
  expect(window.location.hash).toBe("#/reviews/history?run=r1");
  await Promise.resolve();
  window.history.replaceState(null, "", "#/project/%");
  window.dispatchEvent(new HashChangeEvent("hashchange"));
  expect(router.route).toEqual({ page: "history", runId: "r1" });
  expect(window.location.hash).toBe("#/reviews/history?run=r1");
  await Promise.resolve();
  // Simulate external (back/forward) hash change.
  window.location.hash = "#/automations";
  window.dispatchEvent(new HashChangeEvent("hashchange"));
  await vi.waitFor(() => expect(router.route).toEqual({ page: "tasks" }));
});

describe("file routes", () => {
  it("round-trips a project file and its page", () => {
    const route = {
      page: "workspace",
      projectId: "p1",
      file: "paper folder/draft 1.pdf",
      filePage: 12,
    } as const;
    expect(parseRoute(serializeRoute(route))).toEqual(route);
  });

  it("ignores a page number that is not one", () => {
    const path = serializeRoute({ page: "workspace", projectId: "p1" });
    expect(parseRoute(`${path}?file=a.pdf&filePage=-3`)).toEqual({
      page: "workspace",
      projectId: "p1",
      file: "a.pdf",
    });
  });
});

it("opens old Conversations links and saved locations in Projects", () => {
  expect(parseRoute("#/conversations")).toEqual({
    page: "project-index",
    conversations: "all",
  });
  localStorage.setItem("pipeline.ui.route", "#/conversations");
  expect(restoreRoute(localStorage)).toEqual({
    page: "project-index",
    conversations: "all",
  });
  localStorage.removeItem("pipeline.ui.route");
  localStorage.setItem("pipeline.ui.page", "conversations");
  expect(restoreRoute(localStorage)).toEqual({
    page: "project-index",
    conversations: "all",
  });
});

it("preserves a selected designer stage and its return to setup", () => {
  const route = {
    page: "pipeline" as const,
    stageId: "technical review",
    fromSetup: true,
  };
  expect(parseRoute(serializeRoute(route))).toEqual(route);
});

it("round-trips content search positions including byte zero and project automation origins", () => {
  for (const route of [
    { page: "workspace", projectId: "p", file: "résumé/code.do", fileLine: 42 },
    {
      page: "workspace",
      projectId: "p",
      revisionId: "v",
      documentStart: 0,
      documentEnd: 12,
      documentHash: "hash",
      documentPage: 3,
    },
    { page: "tasks", projectId: "p", taskId: "t" },
  ] as const)
    expect(parseRoute(serializeRoute(route))).toEqual(route);
});
it("drops invalid search positions without dropping the destination", () => {
  expect(
    parseRoute("#/project/p?file=code.do&fileLine=Infinity&filePage=1.5"),
  ).toEqual({ page: "workspace", projectId: "p", file: "code.do" });
  expect(parseRoute("#/project/p?revision=v&hash=h&start=8&end=2")).toEqual({
    page: "workspace",
    projectId: "p",
    revisionId: "v",
  });
});

it("opens Automations on a known tab and leaves Active out of the link", () => {
  expect(serializeRoute({ page: "tasks", view: "active" })).toBe(
    "#/automations",
  );
  expect(parseRoute("#/automations?view=unknown&new=yes")).toEqual({
    page: "tasks",
  });
  expect(parseRoute("#/automations?view=scheduled&new=1")).toEqual({
    page: "tasks",
    view: "scheduled",
    create: true,
  });
});

it("restarts at a recovery route until the next navigation", () => {
  router.restartAt({ page: "home" });
  expect(router.restartRoute).toEqual({ page: "home" });
  router.apply({ page: "history" });
  expect(router.restartRoute).toBeNull();
});

describe("Back and Forward", () => {
  beforeEach(() => router.installHashSync());

  it("follows Back and Forward, and Forward stops at the newest place", async () => {
    const forward = vi.spyOn(window.history, "forward");
    router.apply({ page: "tasks" });
    router.apply({ page: "dashboard" });
    router.forward();
    expect(forward).not.toHaveBeenCalled();

    router.back();
    await vi.waitFor(() => expect(router.route).toEqual({ page: "tasks" }));
    expect(window.location.hash).toBe("#/automations");

    router.forward();
    await vi.waitFor(() => expect(router.route).toEqual({ page: "dashboard" }));
    expect(forward).toHaveBeenCalledOnce();

    // A new place drops what was ahead.
    router.back();
    await vi.waitFor(() => expect(router.route).toEqual({ page: "tasks" }));
    router.apply({ page: "settings" });
    router.forward();
    expect(forward).toHaveBeenCalledOnce();
    forward.mockRestore();
  });

  it("returns to the entry it left when the leave guard declines", async () => {
    router.apply({ page: "tasks" });
    router.apply({ page: "dashboard" });
    const guard = vi.fn(async () => false);
    router.setGuard(guard);

    router.back();
    await vi.waitFor(() => expect(guard).toHaveBeenCalledOnce());
    await vi.waitFor(() => expect(window.location.hash).toBe("#/dashboard"));
    expect(router.route).toEqual({ page: "dashboard" });
    // Still at the newest place: nothing ahead to step forward to.
    const forward = vi.spyOn(window.history, "forward");
    router.forward();
    expect(forward).not.toHaveBeenCalled();
    forward.mockRestore();
    expect(guard).toHaveBeenCalledOnce();

    router.setGuard(null);
    router.back();
    await vi.waitFor(() => expect(router.route).toEqual({ page: "tasks" }));
  });

  it("comes back to where a page moved on its own", async () => {
    router.apply({
      page: "workspace",
      projectId: "p",
      destination: "overview",
    });
    router.remember({
      page: "workspace",
      projectId: "p",
      destination: "files",
    });
    expect(window.location.hash).toBe("#/project/p?dest=files");
    router.apply({ page: "tasks" });

    router.back();
    await vi.waitFor(() =>
      expect(router.route).toEqual({
        page: "workspace",
        projectId: "p",
        destination: "files",
      }),
    );
  });
});
