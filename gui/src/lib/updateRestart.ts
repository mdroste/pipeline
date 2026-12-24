// One question before Pipeline stops with work under way: a restart for an
// update, and quitting. Both name the same work and ask Rust the same checks.

import { invoke } from "@tauri-apps/api/core";

export interface RestartWork {
  unsavedChanges: boolean;
  /** New review is filled in and has not been started. */
  reviewDraft?: boolean;
  reviews: boolean;
  /** Reviews that have not started, when they are counted apart. */
  waitingReviews?: number;
  conversations: boolean;
  automations: boolean;
  localJobs?: boolean;
}

export type KnownWork = Omit<RestartWork, "automations" | "localJobs">;
type Confirm = (
  message: string,
  options: { title: string; confirmLabel: string; destructive: boolean },
) => Promise<boolean>;

function joined(items: string[]): string {
  if (items.length < 2) return items.join("");
  return `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`;
}

/** What stopping would interrupt, or null when nothing would be lost. */
export function restartWarning(
  work: RestartWork,
  stopping: "Restarting" | "Quitting" = "Restarting",
): string | null {
  const running = [
    work.reviews && "reviews",
    work.conversations && "conversations",
    work.automations && "automations",
    work.localJobs && "local jobs",
  ].filter((item): item is string => Boolean(item));
  const effects = [
    work.unsavedChanges && "discard your unsaved changes",
    work.reviewDraft && "discard the review you’re setting up",
    running.length > 0 && `stop running ${joined(running)}`,
  ].filter((item): item is string => Boolean(item));
  const waiting = work.waitingReviews ?? 0;
  const sentences = [
    effects.length > 0 && `${stopping} will ${joined(effects)}.`,
    waiting > 0 &&
      `${waiting} ${waiting === 1 ? "review is" : "reviews are"} waiting to run and won’t start.`,
  ].filter((item): item is string => Boolean(item));
  return sentences.length > 0 ? sentences.join(" ") : null;
}

const CHECK_LIMIT_MS = 3000;

/** A native check's answer, or null when it fails or takes too long. Neither
 *  may leave Pipeline unable to stop. */
export function answerWithin<T>(
  check: Promise<T>,
  limit = CHECK_LIMIT_MS,
): Promise<T | null> {
  return new Promise((resolve) => {
    const timer = setTimeout(() => resolve(null), limit);
    void check
      .catch(() => null)
      .then((answer) => {
        clearTimeout(timer);
        resolve(answer);
      });
  });
}

async function stopWarning(
  work: KnownWork,
  stopping: "Restarting" | "Quitting",
  unsure = false,
): Promise<string | null> {
  const [automations, localJobs] = await Promise.all([
    answerWithin(invoke<number>("update_running_automations")),
    answerWithin(invoke<boolean>("update_has_local_jobs")),
  ]);
  return (
    restartWarning(
      {
        ...work,
        automations: (automations ?? 0) > 0,
        localJobs: localJobs === true,
      },
      stopping,
    ) ??
    (unsure || automations === null || localJobs === null
      ? `Pipeline couldn’t check for running work. ${stopping} may stop automations or local jobs.`
      : null)
  );
}

/** Ask before a restart that would interrupt work. */
export async function confirmUpdateRestart(
  work: KnownWork,
  confirmRestart: Confirm,
): Promise<boolean> {
  const warning = await stopWarning(work, "Restarting");
  if (!warning) return true;
  return confirmRestart(warning, {
    title: "Restart Pipeline now?",
    confirmLabel: "Restart now",
    destructive: true,
  });
}

/** Ask before quitting would interrupt work. `unsure` asks in any case, when
 *  Pipeline could not tell whether closing the window quits. So does `always`,
 *  for a key that usually closes a tab. */
export async function confirmQuit(
  work: KnownWork,
  ask: Confirm,
  { unsure = false, always = false } = {},
): Promise<boolean> {
  const warning = await stopWarning(work, "Quitting", unsure);
  if (!warning && !always) return true;
  return ask(
    warning ?? "No tab is open, so closing the window quits Pipeline.",
    {
      title: "Quit Pipeline?",
      confirmLabel:
        work.unsavedChanges || work.reviewDraft ? "Discard and quit" : "Quit",
      destructive: warning !== null,
    },
  );
}
