import { expect, it } from "vitest";
import { claudeSignInEnding, claudeSignInNotice } from "./claudeSignIn";
import type { DepsReport, DepStatus } from "./settingsTypes";

const NOW = Date.parse("2027-01-01T12:00:00Z");
const report = (claude: Partial<DepStatus>): DepsReport => ({
  ready: true,
  deps: [
    {
      name: "Claude CLI",
      found: true,
      version: "2.1.354",
      path: "/usr/local/bin/claude",
      required: true,
      hint: "",
      cli_auth_status: "signed_in",
      ...claude,
    },
  ],
});
const ending = (sign_in_ends?: string, more: Partial<DepStatus> = {}) =>
  claudeSignInEnding(report({ sign_in_ends, ...more }), NOW);

it("warns in the last ten days, again on the last day, and once it has ended", () => {
  expect(ending("2027-01-12T00:00:00Z")).toBeNull();
  expect(ending("2027-01-08T12:00:00Z")).toMatchObject({
    stage: "soon",
    title: "Your Claude sign-in ends on Jan 8, 2027.",
  });
  expect(ending("2027-01-02T09:00:00Z")?.stage).toBe("last-day");
  expect(ending("2026-12-31T00:00:00Z")).toMatchObject({
    stage: "ended",
    title: "Your Claude sign-in has ended.",
  });
});

it("says nothing without a date, or when the check already says signed out", () => {
  expect(ending()).toBeNull();
  expect(ending("not a date")).toBeNull();
  expect(
    ending("2027-01-02T09:00:00Z", { cli_auth_status: "signed_out" }),
  ).toBeNull();
  expect(claudeSignInEnding(null, NOW)).toBeNull();
});

it("identifies each stage of one sign-in, so each is announced once", () => {
  const soon = claudeSignInNotice(ending("2027-01-08T12:00:00Z")!);
  expect(soon.id).not.toBe(
    claudeSignInNotice(ending("2027-01-02T09:00:00Z")!).id,
  );
  expect(soon.title).toBe("Your Claude sign-in ends on Jan 8, 2027");
  expect(soon.action?.route).toEqual({
    page: "settings",
    section: "providers",
  });
});
