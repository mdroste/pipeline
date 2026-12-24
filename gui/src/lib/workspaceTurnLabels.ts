import { payloadText, savedFailure } from "./workspaceTranscript";
import { dateTimeLabel } from "./time";
import type {
  ConversationTurn,
  TranscriptItem,
} from "./workbench/sessionTypes";

/** Stored turn states are provider words; these are what a researcher reads. */
const TURN_STATE_LABELS: Record<string, string> = {
  inProgress: "Working",
  completed: "Completed",
  interrupted: "Stopped",
  failed: "Failed",
};

export function turnStateLabel(
  turn: Pick<ConversationTurn, "state" | "terminalAt">,
): string {
  return (
    TURN_STATE_LABELS[turn.state] ?? (turn.terminalAt ? "Finished" : "Working")
  );
}

/** The newest turn. The store lists turns oldest first. */
export const newestTurn = (
  turns: readonly ConversationTurn[] | undefined,
): ConversationTurn | undefined => turns?.[turns.length - 1];

/** Providers can send pages of text; one failure line stays readable. */
const MAX_FAILURE_CHARACTERS = 600;

/**
 * Why a turn ended early. ChatGPT sends an object with a message; API and Claude
 * turns save the message itself.
 */
export function turnFailureReason(error: unknown): string | null {
  const message =
    error && typeof error === "object" && "message" in error
      ? error.message
      : error;
  if (typeof message !== "string") return null;
  const reason = message.trim();
  if (!reason) return null;
  return reason.length > MAX_FAILURE_CHARACTERS
    ? `${reason.slice(0, MAX_FAILURE_CHARACTERS)}…`
    : reason;
}

/** One sentence that names the reason, ready for another to follow it. */
export function withReason(opening: string, reason?: string | null) {
  if (!reason) return `${opening}.`;
  return `${opening}: ${reason}${/[.!?…]$/.test(reason) ? "" : "."}`;
}

/** What a failure needs to offer a way forward, in the researcher's terms. */
export type FailureCause =
  "signedOut" | "usageLimit" | "connection" | "unknown";

/**
 * The likely cause of a failure, read from its text. Only causes with a clear
 * next step are named; anything else stays unknown and keeps the report link.
 */
export function failureCause(reason: string | null | undefined): FailureCause {
  if (!reason) return "unknown";
  if (/usage limit|rate limit|quota|too many requests|\b429\b/i.test(reason))
    return "usageLimit";
  if (
    /sign(?:ed)? ?(?:in|out)|log(?:ged)? ?(?:in|out)|unauthori[sz]ed|authenticat|\b401\b|access token|api key/i.test(
      reason,
    )
  )
    return "signedOut";
  if (
    /network|connection|disconnected|timed? ?out|overloaded|unavailable|\b50[234]\b/i.test(
      reason,
    )
  )
    return "connection";
  return "unknown";
}

/** One failed or early-ended turn, as the transcript shows it. */
export interface TurnFailure {
  /** One sentence, such as "The response failed: …". */
  text: string;
  turnId: string;
  cause: FailureCause;
}

export interface TurnFailures {
  /** Failure lines to show after these transcript items, by item id. */
  afterItem: Map<string, TurnFailure>;
  /** The newest failed turn with no saved message of its own, if any. */
  atEnd: TurnFailure | null;
}

/**
 * Failed turns to show in the transcript. API and Claude turns also saved the
 * reason as a message, which the transcript leaves out in favor of this line.
 */
export function turnFailures(
  turns: ConversationTurn[],
  items: TranscriptItem[],
): TurnFailures {
  const afterItem = new Map<string, TurnFailure>();
  let atEnd: TurnFailure | null = null;
  for (const turn of [...turns].reverse()) {
    const reason = turnFailureReason(turn.error);
    if (!reason || !turn.terminalAt || turn.state === "completed") continue;
    const own = items.filter(
      (item) => item.turnId === turn.id && !savedFailure(item),
    );
    if (own.some((item) => payloadText(item).includes(reason.slice(0, 80))))
      continue;
    const failure: TurnFailure = {
      text: withReason(
        turn.state === "failed"
          ? "The response failed"
          : "The response ended early",
        reason,
      ),
      turnId: turn.id,
      cause: failureCause(reason),
    };
    const last = own[own.length - 1];
    if (last) afterItem.set(last.id, failure);
    else if (
      !atEnd &&
      turn.createdAt >= (items[items.length - 1]?.createdAt ?? "")
    )
      atEnd = failure;
  }
  return { afterItem, atEnd };
}

/**
 * The words a researcher should see for a warning from the assistant's
 * connection, or null for housekeeping that repairs itself.
 */
export function conversationWarning(message: string): string | null {
  if (
    message.startsWith("Ignored response for unknown or expired request") ||
    message.startsWith("Workbench projection lagged") ||
    message.startsWith("Workbench reconciled only") ||
    message.startsWith("Workbench skipped a turn")
  )
    return null;
  const failed = message.match(/^Workbench could not [^:]*: (.*)$/s);
  if (failed)
    return withReason(
      "Part of this conversation could not be saved, so messages may be missing from it",
      failed[1],
    );
  return message;
}

/** Unparseable values are shown as stored. */
export function turnTimeLabel(iso: string): string {
  return dateTimeLabel(iso) || iso;
}
