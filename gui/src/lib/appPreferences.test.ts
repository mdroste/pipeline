import { beforeEach, expect, it, vi } from "vitest";
import {
  DEFAULT_PREFERENCES,
  PREFERENCES_KEY,
  parsePreferences,
  readAppPreferences,
  saveAppPreferences,
  shouldSendMessage,
  startupRoute,
} from "./appPreferences";
import { clearRouteFailure, markRouteFailed, router } from "./router";

beforeEach(() => localStorage.clear());
it("opens Home by default for missing or corrupt preferences", () => {
  for (const raw of [null, "broken", "null", "[]"])
    expect(parsePreferences(raw)).toEqual(DEFAULT_PREFERENCES);
  localStorage.setItem("pipeline.ui.page", "workspace");
  expect(startupRoute(localStorage)).toEqual({ page: "home" });
  localStorage.setItem("pipeline.ui.route", "#/project/monetary?surface=chat");
  expect(startupRoute(localStorage)).toEqual({ page: "home" });
});
it("allows Dashboard as a startup destination independent of the last route", () => {
  localStorage.setItem("pipeline.ui.route", "#/project/p");
  saveAppPreferences({ startup: "dashboard" });
  expect(startupRoute(localStorage)).toEqual({ page: "dashboard" });
});
it("restores the last route when explicitly selected", () => {
  saveAppPreferences({ startup: "restore" });
  localStorage.setItem("pipeline.ui.page", "workspace");
  expect(startupRoute(localStorage)).toEqual({ page: "workspace" });
  localStorage.setItem("pipeline.ui.route", "#/reviews/history?run=run-7");
  expect(startupRoute(localStorage)).toEqual({
    page: "history",
    runId: "run-7",
  });
  localStorage.setItem("pipeline.ui.route", "#/nowhere");
  expect(startupRoute(localStorage)).toEqual({ page: "workspace" });
  saveAppPreferences({ startup: "home" });
  expect(startupRoute(localStorage)).toEqual({ page: "home" });
  expect(localStorage.getItem("pipeline.workspace.workspaceId")).toBeNull();
});
it("bounds malformed values and retains unrelated preferences when saving", () => {
  const parsed = parsePreferences(
    JSON.stringify({
      interfaceScale: 900,
      editorFontSize: -3,
      reportScale: "large",
      notifyFailure: "false",
      answerBubbles: "false",
      density: "compact",
    }),
  );
  expect(parsed.interfaceScale).toBe(125);
  expect(parsed.editorFontSize).toBe(11);
  expect(parsed.reportScale).toBe(100);
  expect(parsed.notifyFailure).toBe(true);
  expect(parsed.answerBubbles).toBe(true);
  expect(parsePreferences('{"sendShortcut":"mod-enter"}').answerBubbles).toBe(
    true,
  );
  saveAppPreferences({
    density: "compact",
    editorWrap: true,
    answerBubbles: false,
  });
  saveAppPreferences({ reportScale: 125 });
  expect(readAppPreferences()).toMatchObject({
    density: "compact",
    editorWrap: true,
    answerBubbles: false,
    reportScale: 125,
  });
  expect(JSON.parse(localStorage.getItem(PREFERENCES_KEY)!)).toMatchObject({
    version: 1,
    answerBubbles: false,
    reportScale: 125,
  });
});
it("does not apply preferences when persistence fails", () => {
  const write = vi.spyOn(localStorage, "setItem").mockImplementation(() => {
    throw new Error("full");
  });
  expect(() => saveAppPreferences({ editorFontSize: 18 })).toThrow();
  expect(readAppPreferences().editorFontSize).toBe(13);
  write.mockRestore();
});
it("honors send shortcuts without sending IME composition, newlines, or alternate-modifier input", () => {
  const enter = {
    key: "Enter",
    shiftKey: false,
    metaKey: false,
    ctrlKey: false,
    altKey: false,
    isComposing: false,
  };
  expect(shouldSendMessage(enter, "enter")).toBe(true);
  expect(shouldSendMessage(enter, "mod-enter")).toBe(false);
  for (const key of ["metaKey", "ctrlKey"] as const)
    expect(shouldSendMessage({ ...enter, [key]: true }, "mod-enter")).toBe(
      true,
    );
  for (const key of ["shiftKey", "altKey", "isComposing"] as const)
    for (const shortcut of ["enter", "mod-enter"] as const)
      expect(
        shouldSendMessage({ ...enter, metaKey: true, [key]: true }, shortcut),
      ).toBe(false);
});

it.each([
  ["#/settings/providers", "Settings"],
  ["#/help", "Help"],
])("opens Home instead of restoring %s (%s)", (stored) => {
  localStorage.clear();
  localStorage.setItem("pipeline.ui.route", stored);
  localStorage.setItem("pipeline.ui.page", "workspace");
  expect(startupRoute(localStorage)).toEqual({ page: "home" });
});

it("continues research pages when restore is selected", () => {
  saveAppPreferences({ startup: "restore" });
  localStorage.setItem("pipeline.ui.route", "#/reviews/history");
  expect(startupRoute(localStorage)).toEqual({ page: "history" });
  localStorage.setItem("pipeline.ui.route", "#/project/monetary?surface=chat");
  expect(startupRoute(localStorage)).toEqual({
    page: "workspace",
    projectId: "monetary",
    surface: "chat",
  });
});

it("opens Home instead of a destination that failed to render", () => {
  saveAppPreferences({ startup: "restore" });
  localStorage.setItem("pipeline.ui.route", "#/project/monetary?surface=chat");
  markRouteFailed({ page: "workspace", projectId: "monetary" });
  expect(startupRoute(localStorage)).toEqual({ page: "home" });

  // A startup page that failed is skipped as well.
  saveAppPreferences({ startup: "dashboard" });
  markRouteFailed({ page: "dashboard" });
  expect(startupRoute(localStorage)).toEqual({ page: "home" });

  // Any later visit clears the failure; trying again does too.
  router.apply({ page: "history" });
  expect(startupRoute(localStorage)).toEqual({ page: "dashboard" });
  markRouteFailed({ page: "dashboard" });
  clearRouteFailure();
  expect(startupRoute(localStorage)).toEqual({ page: "dashboard" });
});
