import { readAppPreferences, type AppPreferences } from "./appPreferences";
import type { WorkbenchEvent } from "./workbench/runtimeTypes";
import { router } from "./router";
import { notify } from "../components/DialogService";

export type NoticeKind = "completion" | "failure" | "attention";
export interface AppNotice {
  id: string;
  kind: NoticeKind;
  title: string;
  body: string;
  discoveryId?: string;
  action?: { label: string; route: import("./router").AppRoute };
  desktopBody?: string;
  /** True when the event identifies a particular occurrence, not just a recurring source. */
  uniqueEvent?: boolean;
  /** False when the app already shows this notice itself. */
  toast?: boolean;
}
export function notificationsAllowed(
  kind: NoticeKind,
  p: AppPreferences,
  focused: boolean,
) {
  return (
    !(p.suppressFocused && focused) &&
    (kind === "completion"
      ? p.notifyCompletion
      : kind === "failure"
        ? p.notifyFailure
        : p.notifyAttention)
  );
}

export function workspaceNotice(event: WorkbenchEvent): AppNotice | null {
  if (event.kind !== "serverRequest" && event.kind !== "turnCompleted")
    return null;
  const action: AppNotice["action"] = event.sessionId
    ? {
        label: "Open conversation",
        route: {
          page: "workspace",
          surface: "chat",
          sessionId: event.sessionId,
        },
      }
    : undefined;
  const id = `${event.epoch}:${event.sessionId ?? ""}:${event.threadId ?? ""}:${event.turnId ?? ""}`;
  if (event.kind === "serverRequest")
    return {
      action,
      id: `request:${id}:${event.requestId}`,
      uniqueEvent: event.requestId != null,
      kind: "attention",
      title: "Conversation needs attention",
      body: "Open Projects to review a chat request.",
    };
  if (event.status === "completed")
    return {
      action,
      id: `turn:${id}`,
      uniqueEvent: !!event.turnId,
      kind: "completion",
      title: "Reply ready",
      body: "Your conversation has a new reply.",
    };
  if (event.status === "failed")
    return {
      action,
      id: `turn:${id}`,
      uniqueEvent: !!event.turnId,
      kind: "failure",
      title: "Conversation failed",
      body: "Open the conversation to inspect the error.",
    };
  return null; // Stopped turns and connection lifecycle events are not failures.
}

/** A problem in a conversation the researcher has left. */
export function notifyConversationProblem(sessionId: string, message: string) {
  notify(message, "error", {
    label: "Open conversation",
    run: () =>
      void router.navigate({ page: "workspace", sessionId, surface: "chat" }),
  });
}

/** `WAITING_FOR_CHANGE` in orchestration/missions/planning.rs. */
const MISSION_WAITING_FOR_CHANGE = "Waiting for a tracked project change";

/** The `<source>:notice` payload. Missions add what a wait is for. */
export interface AutomationNoticePayload {
  id: string;
  /** What the researcher called it. A discovery is known by its prompt, which
   * notices never show, so it has none. */
  name?: string | null;
  state: string;
  reason?: string | null;
  revision?: number;
  waitingFor?: "input" | "change" | null;
}

export function automationNotice(
  source: string,
  value: AutomationNoticePayload,
): AppNotice | null {
  // An investigation idles between rounds until a tracked project changes;
  // that routine wait needs nothing from the researcher. Notices from older
  // builds carry no `waitingFor`, so the reason text is the fallback.
  if (
    source === "missions" &&
    value.state === "waiting" &&
    (value.waitingFor
      ? value.waitingFor === "change"
      : value.reason === MISSION_WAITING_FOR_CHANGE)
  )
    return null;
  const kind: NoticeKind | null = [
    "completed",
    "finished",
    "done",
    "succeeded",
  ].includes(value.state)
    ? "completion"
    : ["failed", "error"].includes(value.state)
      ? "failure"
      : [
            "attention",
            "waiting",
            "running",
            "blocked",
            "exhausted",
            "awaitingSelection",
            "partial",
          ].includes(value.state)
        ? "attention"
        : null;
  if (!kind) return null;
  const name = source === "discovery" ? "" : (value.name ?? "").trim();
  return {
    id: `${source}:${value.id}:${value.state}:${value.revision ?? value.reason ?? ""}`,
    uniqueEvent: value.revision != null,
    ...(source === "discovery" ? { discoveryId: value.id } : {}),
    ...(source === "tasks"
      ? {
          action: {
            label: "Open automation",
            route: { page: "tasks" as const, taskId: value.id },
          },
        }
      : source === "missions"
        ? {
            action: {
              label: "Open automation",
              route: { page: "tasks" as const, investigationId: value.id },
            },
          }
        : {}),
    kind,
    title:
      kind === "completion"
        ? "Automation complete"
        : kind === "failure"
          ? "Automation failed"
          : "Automation needs attention",
    body: name
      ? `${name}: ${
          kind === "completion"
            ? "open it to read the result."
            : "open it to see what to do next."
        }`
      : NOTICE_BODY,
    // The desktop can show a notice to anyone near the screen.
    desktopBody: NOTICE_BODY,
  };
}
const NOTICE_BODY = "Open Automations to inspect the result or next action.";

let audioContext: AudioContext | null = null;
export async function playNotificationSound() {
  if (typeof AudioContext === "undefined") return;
  audioContext ??= new AudioContext();
  await audioContext.resume();
  const tone = audioContext.createOscillator();
  const volume = audioContext.createGain();
  const start = audioContext.currentTime;
  tone.frequency.value = 660;
  volume.gain.setValueAtTime(0.045, start);
  volume.gain.exponentialRampToValueAtTime(0.001, start + 0.18);
  tone.connect(volume);
  volume.connect(audioContext.destination);
  tone.start(start);
  tone.stop(start + 0.2);
  tone.onended = () => {
    tone.disconnect();
    volume.disconnect();
  };
}

export async function requestDesktopNotifications() {
  const native = await import("@tauri-apps/plugin-notification");
  return (
    (await native.isPermissionGranted()) ||
    (await native.requestPermission()) === "granted"
  );
}

export async function deliverNotice(
  notice: AppNotice,
  focused = document.hasFocus() && document.visibilityState === "visible",
) {
  const p = readAppPreferences();
  if (!notificationsAllowed(notice.kind, p, focused)) return;
  const message = `${notice.title}. ${notice.body}`;
  const kind =
    notice.kind === "failure"
      ? "error"
      : notice.kind === "completion"
        ? "success"
        : "info";
  if (notice.toast === false) {
    /* Sound and desktop delivery below still apply. */
  } else if (notice.action) {
    const { label, route } = notice.action;
    notify(message, kind, { label, run: () => void router.navigate(route) });
  } else if (notice.discoveryId) {
    notify(message, kind, {
      label: "Open portfolio",
      run: () =>
        void router.navigate({
          page: "tasks",
          discoveryId: notice.discoveryId,
        }),
    });
  } else {
    notify(message, kind);
  }
  if (p.notificationSound) void playNotificationSound().catch(() => {});
  if (p.desktopNotifications) {
    try {
      const native = await import("@tauri-apps/plugin-notification");
      // Background events never request permission; enabling the setting owns it.
      if (await native.isPermissionGranted())
        native.sendNotification({
          title: notice.title,
          body: notice.desktopBody ?? notice.body,
        });
    } catch {
      /* The in-app result remains available when native delivery fails. */
    }
  }
}
