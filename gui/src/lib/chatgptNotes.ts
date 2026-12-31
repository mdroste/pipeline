/**
 * The two things a person is told once about their ChatGPT plan: that Pipeline
 * now uses it, and that automations may use it while they are away. Each
 * account remembers its own answers, so neither appears twice.
 */
import { invoke } from "@tauri-apps/api/core";
import { open as openUrl } from "@tauri-apps/plugin-shell";
import { confirmDialog, notify } from "../components/DialogService";
import {
  CHATGPT_USAGE_URL,
  chatgptAccountClient,
  type AccountStatus,
} from "./chatgptAccountClient";

/** Shown when an earlier version's sign-in can no longer be used. */
export const SIGN_IN_AGAIN =
  "Pipeline connects to ChatGPT in a new way. Sign in again to keep using it.";

export const openChatgptUsage = () =>
  void openUrl(CHATGPT_USAGE_URL).catch(() =>
    notify("Couldn’t open ChatGPT in your browser.", "error"),
  );

const unseen = (
  status: AccountStatus | null | undefined,
  note: "welcome" | "automations",
) =>
  status?.account?.status === "chatgpt" && !(status.seen ?? []).includes(note);

let welcoming = false;

/** After a sign-in. Safe to call with every status that arrives. */
export async function afterSignIn(status: AccountStatus | null) {
  if (welcoming) return;
  await welcomeToPlan(status);
  await allowSchedules(status);
}

async function welcomeToPlan(status: AccountStatus | null) {
  if (!unseen(status, "welcome")) return;
  welcoming = true;
  try {
    await confirmDialog(
      "Requests in Pipeline use your ChatGPT plan’s limits. You can see and limit that use in ChatGPT’s settings.",
      {
        title: "You’re using your ChatGPT plan",
        confirmLabel: "Close",
        acknowledgeOnly: true,
      },
    );
    await chatgptAccountClient.noteSeen("welcome");
  } catch {
    // It is offered again the next time the account is read.
  } finally {
    welcoming = false;
  }
}

/**
 * Before an automation starts. Declining doesn't stop it: one that needs
 * ChatGPT asks for attention instead of using the plan.
 */
export async function allowAutomations(): Promise<void> {
  const status = await chatgptAccountClient.status().catch(() => null);
  if (unseen(status, "automations")) await ask();
}

/** Asks before a control that puts an automation to work: one prepared for
 * another account, or stopped for want of this permission. */
export const allowBefore = (action: string): Promise<void> =>
  action === "start" || action === "retry"
    ? allowAutomations()
    : Promise.resolve();

/** The account last asked about its schedules. Not now stands until the app
 * restarts, except where an automation is about to start. */
let asked: string | null = null;

/**
 * For schedules set up before this account signed in. Nobody is there to ask
 * when their next run starts.
 */
export async function allowSchedules(
  known?: AccountStatus | null,
): Promise<void> {
  const status =
    known ?? (await chatgptAccountClient.status().catch(() => null));
  const account = status?.account?.email ?? "";
  if (!unseen(status, "automations") || asked === account) return;
  const schedules = await invoke<
    { enabled: boolean; scope: { connectionId?: string | null } }[]
  >("task_schedules").catch(() => []);
  if (asked === account) return;
  if (!schedules?.some((s) => s.enabled && s.scope.connectionId === "codex"))
    return;
  asked = account;
  await ask();
}

async function ask() {
  const allowed = await confirmDialog(
    "Automations can use your ChatGPT plan while you’re away.",
    {
      title: "Let automations use your ChatGPT plan?",
      confirmLabel: "Allow",
      cancelLabel: "Not now",
    },
  );
  if (allowed) await chatgptAccountClient.noteSeen("automations");
}
