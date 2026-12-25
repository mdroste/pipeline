import { beforeEach, expect, it, vi } from "vitest";
import { appEvents } from "./appEvents";
import {
  CLAUDE_PLAN_NOTICE,
  claudePlanAnswer,
  claudePlanAwaitsNotice,
  claudePlanConfirmed,
  saveClaudePlanAnswer,
} from "./claudePlanNotice";
import type { DepStatus, DepsReport } from "./settingsTypes";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

// Braces matter: a function returned from beforeEach runs as its cleanup.
beforeEach(() => {
  invoke.mockReset().mockResolvedValue(undefined);
});

const report = (claude: Partial<DepStatus>): DepsReport => ({
  ready: false,
  deps: [
    {
      name: "Claude CLI",
      found: true,
      version: "1.0.0",
      path: "/usr/local/bin/claude",
      required: false,
      hint: "",
      ...claude,
    },
  ],
});

it("counts only the current notice as confirmed", () => {
  expect(claudePlanConfirmed(undefined)).toBe(false);
  expect(claudePlanConfirmed({})).toBe(false);
  expect(claudePlanConfirmed({ claude_plan_notice: 0 })).toBe(false);
  expect(claudePlanConfirmed({ claude_plan_notice: CLAUDE_PLAN_NOTICE })).toBe(
    true,
  );
  // An answer to an earlier wording does not carry over to a new one.
  expect(
    claudePlanConfirmed({ claude_plan_notice: CLAUDE_PLAN_NOTICE - 1 }),
  ).toBe(false);
});

it("saves only the answer and tells an open Settings page", async () => {
  const heard = vi.fn();
  const stop = appEvents.on("claude-plan-notice-changed", heard);
  await saveClaudePlanAnswer(true);
  expect(invoke).toHaveBeenCalledWith("save_settings", {
    settings: { claude_plan_notice: CLAUDE_PLAN_NOTICE },
  });
  expect(heard).toHaveBeenCalledWith(claudePlanAnswer(true));

  await saveClaudePlanAnswer(false);
  expect(invoke).toHaveBeenLastCalledWith("save_settings", {
    settings: { claude_plan_notice: 0 },
  });
  stop();
});

it("announces nothing when the answer could not be saved", async () => {
  const heard = vi.fn();
  const stop = appEvents.on("claude-plan-notice-changed", heard);
  invoke.mockRejectedValue(new Error("disk full"));
  await expect(saveClaudePlanAnswer(true)).rejects.toThrow("disk full");
  expect(heard).not.toHaveBeenCalled();
  stop();
});

it("finds a signed-in Claude plan that still waits for the notice", () => {
  expect(claudePlanAwaitsNotice(null)).toBe(false);
  expect(claudePlanAwaitsNotice({ ready: true, deps: [] })).toBe(false);
  expect(
    claudePlanAwaitsNotice(
      report({ cli_auth_status: "signed_in", plan_notice_needed: true }),
    ),
  ).toBe(true);
  expect(claudePlanAwaitsNotice(report({ cli_auth_status: "signed_in" }))).toBe(
    false,
  );
  // Nobody is asked about a plan they are not signed in to.
  expect(
    claudePlanAwaitsNotice(
      report({ cli_auth_status: "signed_out", plan_notice_needed: true }),
    ),
  ).toBe(false);
});
