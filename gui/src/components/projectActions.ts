import { appEvents } from "../lib/appEvents";
import { displayPath } from "../lib/displayPath";
import { studioClient } from "../lib/studioClient";
import { taskClient } from "../lib/taskClient";
import type { Schedule } from "../lib/taskTypes";
import { runtimeClient } from "../lib/workbench/runtimeClient";
import type { Workspace } from "../lib/workbench/sessionTypes";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import { couldnt } from "../lib/workbenchError";
import { confirmDialog, notify, promptDialog } from "./DialogService";

/** Job states that still hold the project's folder. */
const ACTIVE_JOB_STATES = ["queued", "running", "cancelling"];

async function updateProject(
  project: Workspace,
  change: { name: string } | { archived: boolean },
) {
  const { record } = await workspaceClient.updateWorkspace({
    workspaceId: project.id,
    expectedRevision: project.revision,
    operationId: crypto.randomUUID(),
    ...change,
  });
  appEvents.emit("projects-changed", { updated: record });
}

/** Read the name and revision together before editing, even from a summary row. */
export async function renameProject(projectId: string) {
  try {
    const project = await workspaceClient.getWorkspace(projectId);
    const answer = await promptDialog(
      "This changes the name in Pipeline. The folder on disk keeps its name.",
      {
        title: "Rename project",
        label: "Project name",
        defaultValue: project.name,
        confirmLabel: "Rename",
      },
    );
    if (answer === null) return;
    const name = answer.trim();
    if (name === project.name) return;
    if (!name) {
      notify("Enter a project name.", "info");
      return;
    }
    await updateProject(project, { name });
  } catch (cause) {
    notify(couldnt("rename the project", cause), "error");
  }
}

const counted = (count: number, one: string, many: string) =>
  count === 1 ? `the ${one}` : `the ${count} ${many}`;

/** What still runs in a project. A check that cannot be read is null. */
async function runningWork(projectId: string) {
  const [turns, jobs, schedules] = await Promise.all([
    runtimeClient.activeTurns().catch(() => null),
    studioClient.jobs(projectId).catch(() => null),
    taskClient.schedules().catch(() => null),
  ]);
  return {
    responses:
      turns?.filter((turn) => turn.workspaceId === projectId).length ?? null,
    jobs:
      jobs?.filter((job) => ACTIVE_JOB_STATES.includes(job.state)).length ??
      null,
    schedules:
      schedules?.filter(
        (schedule) =>
          schedule.enabled && schedule.scope.workspaceId === projectId,
      ) ?? null,
  };
}

/** Pause the schedules of a project moved to Trash. Returns how many could not be paused. */
async function pauseSchedules(schedules: Schedule[]) {
  const results = await Promise.allSettled(
    schedules.map((schedule) => taskClient.updateSchedule(schedule, false)),
  );
  return results.filter((result) => result.status === "rejected").length;
}

/**
 * Moves a project to Trash, where it stays recoverable even with no
 * accessible folder. Responses and local jobs must be stopped first; the
 * project's scheduled automations are paused, because each run needs a new
 * conversation, which a project in Trash cannot start.
 */
export async function deleteProject(projectId: string): Promise<boolean> {
  try {
    const project = await workspaceClient.getWorkspace(projectId);
    if (project.archivedAt) return false;
    const work = await runningWork(project.id);
    const running = [
      work.responses && counted(work.responses, "answer", "answers"),
      work.jobs && counted(work.jobs, "local job", "local jobs"),
    ].filter((item): item is string => Boolean(item));
    if (running.length) {
      await confirmDialog(
        `Stop ${running.join(" and ")} running in this project before moving it to Trash.`,
        {
          title: `“${project.name}” is in use`,
          confirmLabel: "Close",
          acknowledgeOnly: true,
        },
      );
      return false;
    }
    const schedules = work.schedules ?? [];
    const names = schedules.map((schedule) => `• ${schedule.name}`).join("\n");
    const paused = schedules.length
      ? `\n\nThese scheduled automations will be paused:\n${names}\nYou can resume them on the Automations page after restoring the project.`
      : "";
    const unchecked =
      work.responses === null || work.jobs === null || work.schedules === null
        ? "\n\nPipeline couldn’t check for running answers, local jobs or scheduled automations in this project."
        : "";
    const folder = project.root ? `\n\n${displayPath(project.root)}` : "";
    const confirmed = await confirmDialog(
      `The project and its conversations move to Trash. You can restore them from All projects. Files on disk stay where they are.${paused}${unchecked}${folder}`,
      {
        title: `Move “${project.name}” to Trash?`,
        confirmLabel: "Move to Trash",
        destructive: true,
      },
    );
    if (!confirmed) return false;
    await updateProject(project, { archived: true });
    const failed = await pauseSchedules(schedules);
    if (failed)
      notify(
        `The project was moved to Trash, but ${failed === 1 ? "one scheduled automation" : `${failed} scheduled automations`} could not be paused. Pause ${failed === 1 ? "it" : "them"} on the Automations page.`,
        "error",
      );
    return true;
  } catch (cause) {
    notify(couldnt("move the project to Trash", cause), "error");
    return false;
  }
}

export function restoreProject(project: Workspace) {
  return updateProject(project, { archived: false });
}
