import { beforeEach, expect, it, vi } from "vitest";
import {
  firstRunView,
  GET_STARTED_KEY,
  onGetStartedRequest,
  openGetStarted,
  parseGetStarted,
  readGetStarted,
  saveGetStarted,
  shouldOfferGetStarted,
} from "./getStarted";

beforeEach(() => localStorage.clear());

it("offers the guide once on a first launch and not after it is closed", () => {
  expect(readGetStarted()).toBeNull();
  expect(shouldOfferGetStarted()).toBe(true);
  saveGetStarted({ dismissedAt: "2026-10-28T12:00:00.000Z" });
  expect(shouldOfferGetStarted()).toBe(false);
  expect(JSON.parse(localStorage.getItem(GET_STARTED_KEY)!)).toEqual({
    version: 1,
    dismissedAt: "2026-10-28T12:00:00.000Z",
  });
});

it("keeps the guide's step and drops the earlier review-or-project choice", () => {
  const parse = (record: object) => parseGetStarted(JSON.stringify(record));
  expect(parse({ step: 3, goal: "project" })).toEqual({
    version: 1,
    step: 3,
    dismissedAt: null,
  });
  expect(parse({ step: 4 })).toEqual({ version: 1, dismissedAt: null });
  expect(parse({ step: -1 })).toEqual({ version: 1, dismissedAt: null });
});

it("keeps a dismissal saved with the earlier kind-of-work choice", () => {
  localStorage.setItem(
    GET_STARTED_KEY,
    JSON.stringify({
      version: 1,
      dismissedAt: "2026-10-28T12:00:00.000Z",
      persona: "r-word",
    }),
  );
  expect(shouldOfferGetStarted()).toBe(false);
  saveGetStarted({ dismissedAt: "2026-10-29T12:00:00.000Z" });
  expect(JSON.parse(localStorage.getItem(GET_STARTED_KEY)!)).toEqual({
    version: 1,
    dismissedAt: "2026-10-29T12:00:00.000Z",
  });
});

it("comes back when Pipeline quit before the guide was closed", () => {
  localStorage.setItem("pipeline.ui.theme", "dark");
  // Someone who opened it from Settings was never offered it.
  saveGetStarted({ step: 1 });
  expect(shouldOfferGetStarted()).toBe(false);
  saveGetStarted({ offered: true });
  expect(shouldOfferGetStarted()).toBe(true);
  saveGetStarted({ dismissedAt: "2026-12-23T12:00:00.000Z" });
  expect(shouldOfferGetStarted()).toBe(false);
});

it("does not open over an existing installation's work", () => {
  localStorage.setItem("pipeline.ui.route", "#/projects");
  expect(shouldOfferGetStarted()).toBe(false);
  localStorage.clear();
  // Unrelated keys (for example the theme) are not Pipeline state.
  localStorage.setItem("theme", "dark");
  expect(shouldOfferGetStarted()).toBe(true);
});

it("tolerates corrupt records and unavailable storage", () => {
  expect(parseGetStarted("broken")).toEqual({
    version: 1,
    dismissedAt: null,
  });
  expect(parseGetStarted(JSON.stringify({ dismissedAt: 7 }))).toEqual({
    version: 1,
    dismissedAt: null,
  });
  const unavailable = {
    getItem: () => {
      throw new Error("blocked");
    },
    setItem: () => {
      throw new Error("blocked");
    },
    get length(): number {
      throw new Error("blocked");
    },
    key: () => null,
  };
  expect(shouldOfferGetStarted(unavailable)).toBe(false);
  expect(() =>
    saveGetStarted({ dismissedAt: null }, unavailable),
  ).not.toThrow();
});

it("opens the Welcome card once, then the guide, on a first launch", () => {
  expect(firstRunView()).toBe("welcome");
  // Quitting before answering the card brings the card back.
  saveGetStarted({ offered: true, planNoticeOffered: true });
  localStorage.setItem("pipeline.ui.theme", "dark");
  expect(firstRunView()).toBe("welcome");
  saveGetStarted({ welcomed: true });
  expect(firstRunView()).toBe("setup");
  expect(readGetStarted()).toEqual({
    version: 1,
    dismissedAt: null,
    offered: true,
    welcomed: true,
    planNoticeOffered: true,
  });
  saveGetStarted({ dismissedAt: "2026-12-24T12:00:00.000Z" });
  expect(firstRunView()).toBeNull();
});

it("shows no Welcome card over an existing installation's work", () => {
  localStorage.setItem("pipeline.ui.route", "#/projects");
  expect(firstRunView()).toBeNull();
});

it("delivers open requests only to mounted listeners", () => {
  const listener = vi.fn();
  const stop = onGetStartedRequest(listener);
  openGetStarted();
  openGetStarted("example");
  openGetStarted("welcome");
  stop();
  openGetStarted();
  expect(listener.mock.calls).toEqual([["setup"], ["example"], ["welcome"]]);
});
