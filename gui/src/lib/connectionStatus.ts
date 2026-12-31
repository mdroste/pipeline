/**
 * One vocabulary for whether a model connection is ready. Settings, Get
 * started, and the setup check derive a state from what they know; this module
 * owns each state's words and tone, so the same question gets the same answer
 * everywhere. It holds no state and calls nothing.
 */
import type { AccountStatus } from "./chatgptAccountClient";
import { claudePlanConfirmed } from "./claudePlanNotice";
import { connectionDescription, type ConnectionId } from "./connections";
import { dependencyAvailable } from "./dependencyReadiness";
import type { DepsReport, DepStatus, Settings } from "./settingsTypes";

export type ConnectionState =
  | "connected"
  | "sign-in-needed"
  | "api-key-needed"
  /** A signed-in Claude plan whose notice is not confirmed yet. */
  | "confirmation-needed"
  | "problem"
  | "not-checked"
  /** Transient: a check is under way. */
  | "checking"
  /** Transient: Settings is saving the change a check depends on. */
  | "saving";

export type ConnectionTone = "ok" | "attention" | "error" | "idle";

export interface ConnectionPresentation {
  tone: ConnectionTone;
  label: string;
}

const PRESENTATION: Record<ConnectionState, ConnectionPresentation> = {
  connected: { tone: "ok", label: "Connected" },
  "sign-in-needed": { tone: "attention", label: "Sign-in needed" },
  "api-key-needed": { tone: "attention", label: "API key needed" },
  "confirmation-needed": { tone: "attention", label: "Confirmation needed" },
  problem: { tone: "error", label: "Problem" },
  "not-checked": { tone: "idle", label: "Not checked" },
  checking: { tone: "idle", label: "Checking…" },
  saving: { tone: "idle", label: "Saving…" },
};

export function connectionPresentation(
  state: ConnectionState,
): ConnectionPresentation {
  return PRESENTATION[state];
}

/**
 * The shared ChatGPT account. `status` is undefined while the first read is
 * on its way and null when a read returned nothing.
 */
export function chatgptConnectionState(
  status: AccountStatus | null | undefined,
  error?: string | null,
): ConnectionState {
  if (error) return "problem";
  if (status === undefined) return "checking";
  if (!status?.account) return "not-checked";
  if (status.error) return "problem";
  if (status.account.status === "chatgpt") return "connected";
  if (status.account.status === "unsupported") return "problem";
  return "sign-in-needed";
}

/**
 * What a connection needs before it can answer, for one that
 * `connectionAvailability` found missing.
 */
export function missingConnectionState(
  id: ConnectionId,
  settings: Settings,
  report: DepsReport | null | undefined,
): ConnectionState {
  if (id === "local") return "problem";
  if (connectionDescription(id).access === "api") return "api-key-needed";
  const cli = report?.deps.find(({ name }) => name === "Claude CLI");
  return id === "claude" &&
    !claudePlanConfirmed(settings) &&
    cli?.cli_auth_status === "signed_in"
    ? "confirmation-needed"
    : "sign-in-needed";
}

/**
 * A provider row from the native readiness report. A missing row is still
 * loading or was never checked.
 */
export function dependencyConnectionState(
  dep: DepStatus | undefined,
  loading = false,
): ConnectionState {
  if (!dep) return loading ? "checking" : "not-checked";
  if (dependencyAvailable(dep)) return "connected";
  if (dep.plan_notice_needed && dep.cli_auth_status === "signed_in")
    return "confirmation-needed";
  // API-mode providers report "direct API" in place of a CLI version; Google
  // is always an API key.
  if (dep.version === "direct API" || dep.name === "Google API")
    return "api-key-needed";
  // A configured local server that does not answer.
  if (dep.name === "Local LLM server") return "problem";
  if (dep.cli_auth_status === "unknown") return "not-checked";
  return "sign-in-needed";
}
