/** Every event Pipeline's native side sends to this window, by name and
 * payload. Listen through `listenNative`, so a misspelled name or a payload
 * that isn't sent fails to compile. scripts/event-surface.test.mjs checks that
 * the native side sends each one. Events within the window are in appEvents. */
import {
  listen,
  type EventCallback,
  type UnlistenFn,
} from "@tauri-apps/api/event";
import type { AutomationNoticePayload } from "./appNotifications";
import type { EngineDownloadProgress } from "./engineTypes";
import type {
  LlmRequestDetails,
  ProviderLimitNotice,
  ReviewRoutingSummary,
  SessionResponse,
} from "./reviewRuntimeTypes";
import type { RunQueueSnapshot } from "./reviewTypes";
import type { StagePayload, UsagePayload } from "./runViews";
import type {
  UpdateInfo,
  UpdateInstallState,
  UpdateStatus,
} from "./updateTypes";
import type { WorkbenchEvent } from "./workbench/runtimeTypes";

/** Events from one run carry its queue key; untagged events are ignored. */
type Tagged<T> = T & { runKey?: string };

/** What changed. A deletion names nothing. */
type Changed = { id: string; state: string } | null;

export interface NativeEventMap {
  "app:quit-requested": null;

  "menu:close-tab": null;
  "menu:history-back": null;
  "menu:history-forward": null;
  "menu:new-conversation": null;
  "menu:open-settings": null;
  "menu:toggle-sidebar": null;

  "update-available": UpdateInfo;
  "update-install": UpdateInstallState;
  "update-status": UpdateStatus;

  "chatgpt:account-changed": null;

  "engines:changed": Record<string, never>;
  "engines:download": { download: EngineDownloadProgress | null };
  "engines:log": { line: string };
  "engines:phase": { engine: string; phase: string; status: string };

  "runs:queue": RunQueueSnapshot;
  "pipeline:stage": Tagged<StagePayload>;
  "pipeline:pass": Tagged<{
    name: string;
    status: string;
    item?: string | null;
  }>;
  "pipeline:routing": Tagged<ReviewRoutingSummary>;
  "pipeline:provider-limit": Tagged<ProviderLimitNotice>;
  "pipeline:log": Tagged<{
    line: string;
    session?: number | null;
    label?: string | null;
    level?: string;
    pass?: string | null;
    request?: LlmRequestDetails;
    response?: SessionResponse;
  }>;
  "pipeline:usage": Tagged<UsagePayload>;

  "tasks:changed": null;
  "missions:changed": Changed;
  "discovery:changed": Changed;
  "tasks:notice": AutomationNoticePayload;
  "missions:notice": AutomationNoticePayload;
  "discovery:notice": AutomationNoticePayload;
  "tasks:error": string;

  "workbench:event": WorkbenchEvent;
  /** Events were dropped because this window fell behind. */
  "workbench:event-lagged": { epoch: number; skipped: number };
  "project-check-completed": { workspaceId: string; error?: string };
}

export const listenNative = <K extends keyof NativeEventMap>(
  event: K,
  handler: EventCallback<NativeEventMap[K]>,
): Promise<UnlistenFn> => listen<NativeEventMap[K]>(event, handler);
