/**
 * The Claude plan notice: what a researcher confirms before Pipeline uses a
 * Claude subscription. The native guard in agent_runtime/claude.rs refuses
 * subscription model calls until the saved number reaches this one, so the
 * controls here only record the answer; they are not the gate.
 */
import { appEvents } from "./appEvents";
import { settingsClient } from "./settingsClient";
import type { DepsReport, Settings } from "./settingsTypes";

/** Matches `PLAN_NOTICE` in agent_runtime/claude.rs. */
export const CLAUDE_PLAN_NOTICE = 1;

/** Anthropic's own page on running Claude Code inside other products. */
export const CLAUDE_PLAN_RULES_URL =
  "https://code.claude.com/docs/en/legal-and-compliance";

/** What the researcher agrees to, in their own voice, for a checkbox. */
export const CLAUDE_PLAN_STATEMENT =
  "I understand that using my Claude plan in Pipeline is likely, not certainly, allowed by Anthropic’s terms, and that Anthropic can change them or restrict my account at any time.";

/** Under the checkbox in both states, so confirming never shifts the layout. */
export const CLAUDE_PLAN_EFFECT =
  "Pipeline won’t use a Claude plan without this.";

export function claudePlanConfirmed(
  settings: Pick<Settings, "claude_plan_notice"> | null | undefined,
): boolean {
  return (settings?.claude_plan_notice ?? 0) >= CLAUDE_PLAN_NOTICE;
}

/** The setting to save for an answer. */
export const claudePlanAnswer = (confirmed: boolean) => ({
  claude_plan_notice: confirmed ? CLAUDE_PLAN_NOTICE : 0,
});

/**
 * Saves an answer given outside Settings: only this setting is written, and
 * an open Settings page is told, since its draft holds the earlier answer.
 */
export async function saveClaudePlanAnswer(confirmed: boolean): Promise<void> {
  const answer = claudePlanAnswer(confirmed);
  await settingsClient.save({ settings: answer });
  appEvents.emit("claude-plan-notice-changed", answer);
}

/** Whether the readiness check found a signed-in Claude plan that waits. */
export function claudePlanAwaitsNotice(
  report: DepsReport | null | undefined,
): boolean {
  const claude = report?.deps.find((dep) => dep.name === "Claude CLI");
  return (
    claude?.plan_notice_needed === true &&
    claude.cli_auth_status === "signed_in"
  );
}
