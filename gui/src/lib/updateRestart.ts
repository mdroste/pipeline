import { invoke } from "@tauri-apps/api/core";

export interface RestartWork {
  unsavedChanges: boolean;
  reviews: boolean;
  conversations: boolean;
  automations: boolean;
  localJobs?: boolean;
}

function joined(items: string[]): string {
  if (items.length < 2) return items.join("");
  return `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`;
}

/** What a restart would interrupt, or null when nothing would be lost. */
export function restartWarning(work: RestartWork): string | null {
  const running = [
    work.reviews && "reviews",
    work.conversations && "conversations",
    work.automations && "automations",
    work.localJobs && "local jobs",
  ].filter((item): item is string => Boolean(item));
  const effects = [
    work.unsavedChanges && "discard your unsaved changes",
    running.length > 0 && `stop running ${joined(running)}`,
  ].filter((item): item is string => Boolean(item));
  return effects.length > 0 ? `Restarting will ${joined(effects)}.` : null;
}

/** Ask before a restart that would interrupt work. */
export async function confirmUpdateRestart(
  work: Omit<RestartWork, "automations" | "localJobs">,
  confirmRestart: (
    message: string,
    options: { title: string; confirmLabel: string; destructive: boolean },
  ) => Promise<boolean>,
): Promise<boolean> {
  const [automations, localJobs] = await Promise.all([
    invoke<number>("update_running_automations").catch(() => null),
    invoke<boolean>("update_has_local_jobs").catch(() => null),
  ]);
  const warning =
    restartWarning({
      ...work,
      automations: (automations ?? 0) > 0,
      localJobs: localJobs === true,
    }) ??
    (automations === null || localJobs === null
      ? "Pipeline couldn’t check for running work. Restarting may stop automations or local jobs."
      : null);
  if (!warning) return true;
  return confirmRestart(warning, {
    title: "Restart Pipeline now?",
    confirmLabel: "Restart now",
    destructive: true,
  });
}
