/**
 * The two things a person is told once about their ChatGPT plan: that Pipeline
 * now uses it, and that automations may use it while they are away. Each
 * account remembers its own answers, so neither appears twice.
 */
import { open as openUrl } from "@tauri-apps/plugin-shell";
import { confirmDialog, notify } from "../components/DialogService";
import {
  CHATGPT_USAGE_URL,
  chatgptAccountClient,
  type AccountStatus,
} from "./chatgptAccountClient";

export const openChatgptUsage = () =>
  void openUrl(CHATGPT_USAGE_URL).catch(() =>
    notify("Couldn't open ChatGPT in your browser."),
  );

const unseen = (
  status: AccountStatus | null | undefined,
  note: "welcome" | "automations",
) =>
  status?.account?.status === "chatgpt" && !(status.seen ?? []).includes(note);

let welcoming = false;

/** After a first sign-in. Safe to call with every status that arrives. */
export async function welcomeToPlan(status: AccountStatus | null) {
  if (welcoming || !unseen(status, "welcome")) return;
  welcoming = true;
  try {
    await confirmDialog(
      "Requests in Pipeline use your ChatGPT plan's limits. You can see and limit that use in ChatGPT's settings.",
      {
        title: "You're using your ChatGPT plan",
        confirmLabel: "Got it",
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
  if (!unseen(status, "automations")) return;
  const allowed = await confirmDialog(
    "Automations can use your ChatGPT plan while you're away.",
    {
      title: "Let automations use your ChatGPT plan?",
      confirmLabel: "Allow",
      cancelLabel: "Not now",
    },
  );
  if (allowed) await chatgptAccountClient.noteSeen("automations");
}
