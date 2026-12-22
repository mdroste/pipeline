/**
 * The warning that a Claude Code sign-in is about to end. Claude Code can renew
 * its access for only so long; then every review, conversation and automation
 * on that sign-in fails until someone signs in again.
 */
import type { AppNotice } from "./appNotifications";
import type { DepsReport } from "./settingsTypes";
import { dateLabel } from "./time";

const DAY = 24 * 60 * 60 * 1000;
/** Claude Code starts its own warning this far ahead. */
const WARN_AHEAD = 10 * DAY;

export interface ClaudeSignInEnding {
  ends: string;
  title: string;
  /** Said once early, and once more on the last day. */
  stage: "soon" | "last-day" | "ended";
}

/** Null while the end is far off, unknown, or already reported as signed out. */
export function claudeSignInEnding(
  report: DepsReport | null | undefined,
  now = Date.now(),
): ClaudeSignInEnding | null {
  const claude = report?.deps.find((dep) => dep.name === "Claude CLI");
  const ends = claude?.sign_in_ends;
  if (!ends || claude.cli_auth_status !== "signed_in") return null;
  const left = Date.parse(ends) - now;
  if (Number.isNaN(left) || left > WARN_AHEAD) return null;
  // The report can be older than the end of the sign-in it describes.
  return left <= 0
    ? { ends, stage: "ended", title: "Your Claude sign-in has ended." }
    : {
        ends,
        stage: left <= DAY ? "last-day" : "soon",
        title: `Your Claude sign-in ends on ${dateLabel(ends)}.`,
      };
}

export function claudeSignInNotice(ending: ClaudeSignInEnding): AppNotice {
  return {
    id: `claude-sign-in:${ending.ends}:${ending.stage}`,
    kind: "attention",
    uniqueEvent: true,
    title: ending.title.slice(0, -1),
    body: "Run claude auth login in Terminal so reviews, conversations and automations that use Claude keep working.",
    action: {
      label: "Open Settings",
      route: { page: "settings", section: "providers" },
    },
  };
}
